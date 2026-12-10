//! A session's batches, made from the recorder: each second the session takes what the recorder
//! added since (`Session::pull`), the seconds in their short form and the events, and sums the
//! times of the systems, zones and passes over the minute; each minute it hands them over as a
//! `ClientBatch` (`Session::batch`). Plain data, free of Bevy's schedules, tested on a recorder
//! filled by hand.

use std::collections::HashMap;

use rustcraft_protocol::telemetry::{
    ClientBatch, Culprit, EventKind, EventSample, Measure, MinuteSample, SecondSample,
    ServerSample, SessionHeader, TELEMETRY_SCHEMA,
};
use uuid::Uuid;

use crate::perf_report::recorder::{
    EventKind as Recorded, FrameSystem, Place, Recorder, Second, ServerSecond, OUTSIDE,
};
use crate::perf_report::systems::is_wrapper;

/// The most systems and zones a minute keeps, the longest in all first: a batch stays far under
/// the hub's 512 KiB.
const MAX_SYSTEMS: usize = 300;
const MAX_ZONES: usize = 200;
/// The most events a batch keeps; the rest of a minute that had more are dropped.
const MAX_EVENTS: usize = 1000;
/// What a hitch names of what took the most of it.
const HITCH_TOP: usize = 6;
/// A zone of main that took this share of a hitch names it.
const ZONE_SHARE: f32 = 0.25;

/// A time summed over a minute: the total, the runs and the longest run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sum {
    total: f32,
    runs: u32,
    max: f32,
}

impl Sum {
    fn add(&mut self, total: f32, runs: u32, max: f32) {
        self.total += total;
        self.runs += runs;
        self.max = self.max.max(max);
    }
}

/// A stay in a world, from loading it to leaving it, as telemetry sends it.
pub struct Session {
    pub id: Uuid,
    pub started_at_ms: i64,
    /// The recorder's time when it began: the session's times are counted from it.
    origin: f32,
    header: Option<SessionHeader>,
    seq: u32,
    /// The recorder's time of the last second taken.
    last_second: f32,
    /// `Recorder::events_pushed` at the last pull.
    events_seen: u64,
    seconds: Vec<SecondSample>,
    events: Vec<EventSample>,
    /// The start of the minute summed, in the session's time.
    minute: f32,
    systems: HashMap<u16, Sum>,
    zones: HashMap<u16, Sum>,
    /// By pass and side: `true` on the GPU. Summed are the means of the seconds.
    passes: HashMap<(u16, bool), Sum>,
    messages: HashMap<u16, u32>,
}

impl Session {
    /// A session beginning at `now` (the recorder's time). The events of the last half second
    /// are its own: the change of state that began it is pushed earlier in the same frame.
    pub fn new(
        id: Uuid,
        recorder: &Recorder,
        now: f32,
        started_at_ms: i64,
        header: SessionHeader,
    ) -> Self {
        let recent = recorder
            .events
            .iter()
            .rev()
            .take_while(|e| e.t >= now - 0.5)
            .count() as u64;
        Self {
            id,
            started_at_ms,
            origin: now,
            header: Some(header),
            seq: 0,
            last_second: recorder.seconds.back().map_or(f32::MIN, |s| s.t),
            events_seen: recorder.events_pushed.saturating_sub(recent),
            seconds: Vec::new(),
            events: Vec::new(),
            minute: 0.,
            systems: HashMap::new(),
            zones: HashMap::new(),
            passes: HashMap::new(),
            messages: HashMap::new(),
        }
    }

    /// `t` of the recorder in the session's time.
    pub fn time(&self, t: f32) -> f32 {
        (t - self.origin).max(0.)
    }

    /// Takes the seconds and the events the recorder added since the last pull; says where
    /// they begin, for `fresh`.
    pub fn pull(&mut self, recorder: &Recorder) -> Fresh {
        let from = Fresh {
            seconds: self.seconds.len(),
            events: self.events.len(),
        };
        let fresh = recorder
            .seconds
            .iter()
            .rev()
            .take_while(|s| s.t > self.last_second)
            .count();
        let skip = recorder.seconds.len() - fresh;
        for second in recorder.seconds.iter().skip(skip) {
            let t = self.time(second.t);
            self.seconds.push(second_sample(second, t));
            self.add_to_minute(second);
            self.last_second = second.t;
        }
        let fresh = recorder
            .events_pushed
            .saturating_sub(self.events_seen)
            .min(recorder.events.len() as u64) as usize;
        let skip = recorder.events.len() - fresh;
        for event in recorder.events.iter().skip(skip) {
            if let Some(kind) = event_kind(&event.kind) {
                self.push(event.t, kind);
            }
        }
        self.events_seen = recorder.events_pushed;
        from
    }

    /// The seconds and the events taken by the pull that returned `from`.
    pub fn fresh(&self, from: Fresh) -> (&[SecondSample], &[EventSample]) {
        (&self.seconds[from.seconds..], &self.events[from.events..])
    }

    /// Adds an event at `t` of the session (not of the recorder).
    pub fn push_at(&mut self, t: f32, kind: EventKind) {
        self.push(t + self.origin, kind);
    }

    /// Adds an event at `t` of the recorder.
    pub fn push(&mut self, t: f32, kind: EventKind) {
        if self.events.len() < MAX_EVENTS {
            let t = self.time(t);
            self.events.push(EventSample { t, kind });
        }
    }

    fn add_to_minute(&mut self, second: &Second) {
        for &(id, total, runs, max) in &second.systems {
            self.systems.entry(id).or_default().add(total, runs, max);
        }
        for &(id, total, runs, max) in &second.scopes {
            self.zones.entry(id).or_default().add(total, runs, max);
        }
        for &(id, gpu, cpu) in &second.passes {
            self.passes.entry((id, true)).or_default().add(gpu, 1, gpu);
            self.passes.entry((id, false)).or_default().add(cpu, 1, cpu);
        }
        for &(id, count) in &second.messages {
            *self.messages.entry(id).or_default() += count;
        }
    }

    /// The batch of what was taken since the last one, and starts the next. `names` and
    /// `places` are the recorder's, which name the systems, zones, passes and messages.
    pub fn batch(
        &mut self,
        names: &[String],
        places: &HashMap<u16, Place>,
        ended: bool,
    ) -> ClientBatch {
        self.take(ended).finish(names, places)
    }

    /// What was taken since the last batch, moved out (no copy): the next batch, to be named
    /// and finished off the main thread (`Taken::finish`).
    pub fn take(&mut self, ended: bool) -> Taken {
        let minute = self.minute;
        self.minute = self.seconds.last().map_or(self.minute, |s| s.t);
        let batch = ClientBatch {
            schema: TELEMETRY_SCHEMA,
            session: self.id,
            seq: self.seq,
            started_at_ms: self.started_at_ms,
            header: self.header.take(),
            seconds: std::mem::take(&mut self.seconds),
            minutes: Vec::new(),
            events: std::mem::take(&mut self.events),
            ended,
        };
        self.seq += 1;
        Taken {
            batch,
            origin: self.origin,
            minute,
            systems: std::mem::take(&mut self.systems),
            zones: std::mem::take(&mut self.zones),
            passes: std::mem::take(&mut self.passes),
            messages: std::mem::take(&mut self.messages),
        }
    }

    /// The last batch of a session that ends in a panic: what was taken since the last batch,
    /// without the minute's times, whose names stay with the recorder.
    pub fn panic_batch(&mut self, message: String, location: Option<String>) -> ClientBatch {
        let t = self.seconds.last().map_or(0., |s| s.t) + self.origin;
        self.push(t, EventKind::Panic { message, location });
        self.systems.clear();
        self.zones.clear();
        self.passes.clear();
        self.messages.clear();
        self.batch(&[], &HashMap::new(), true)
    }
}

/// A batch taken from its session, its minute's times still by id.
pub struct Taken {
    batch: ClientBatch,
    /// The session's start, in the recorder's time.
    origin: f32,
    minute: f32,
    systems: HashMap<u16, Sum>,
    zones: HashMap<u16, Sum>,
    passes: HashMap<(u16, bool), Sum>,
    messages: HashMap<u16, u32>,
}

impl Taken {
    /// Adds an event at `t` of the recorder.
    pub fn push(&mut self, t: f32, kind: EventKind) {
        if self.batch.events.len() < MAX_EVENTS {
            let t = (t - self.origin).max(0.);
            self.batch.events.push(EventSample { t, kind });
        }
    }

    /// The batch, its minute's times named by `names` and `places`, the recorder's.
    pub fn finish(self, names: &[String], places: &HashMap<u16, Place>) -> ClientBatch {
        let Taken {
            mut batch,
            minute,
            systems,
            zones,
            passes,
            messages,
            ..
        } = self;
        let name = |id: u16| names.get(id as usize).cloned().unwrap_or_default();
        let summed =
            !systems.is_empty() || !zones.is_empty() || !passes.is_empty() || !messages.is_empty();
        if summed {
            let systems = measures(systems, MAX_SYSTEMS, |id| {
                let name = name(id);
                let place = places.get(&id).map(|place| {
                    if is_wrapper(&name) {
                        Place::Wrapper.name()
                    } else {
                        place.name()
                    }
                });
                (name, place.map(str::to_string))
            });
            let zones = measures(zones, MAX_ZONES, |id| (name(id), None));
            let passes = measures(passes, usize::MAX, |(id, gpu)| {
                (name(id), Some(if gpu { "gpu" } else { "cpu" }.to_string()))
            });
            let mut messages: Vec<(String, u32)> = messages
                .into_iter()
                .map(|(id, count)| (name(id), count))
                .collect();
            messages.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            batch.minutes.push(MinuteSample {
                t: minute,
                systems,
                zones,
                passes,
                messages,
            });
        }
        batch
    }
}

/// Where the seconds and the events a pull took begin.
#[derive(Clone, Copy, Debug)]
pub struct Fresh {
    seconds: usize,
    events: usize,
}

/// The sums of `by_id`, the longest in all first, `keep` at most, named by `name`.
fn measures<K>(
    by_id: HashMap<K, Sum>,
    keep: usize,
    name: impl Fn(K) -> (String, Option<String>),
) -> Vec<Measure> {
    let mut sums: Vec<(K, Sum)> = by_id.into_iter().collect();
    sums.sort_by(|a, b| b.1.total.total_cmp(&a.1.total));
    sums.truncate(keep);
    sums.into_iter()
        .map(|(id, sum)| {
            let (name, place) = name(id);
            Measure {
                name,
                place,
                total_ms: sum.total,
                runs: sum.runs,
                max_ms: sum.max,
            }
        })
        .collect()
}

/// A second of the recorder in its short form, at `t` of the session.
pub fn second_sample(s: &Second, t: f32) -> SecondSample {
    let stat = |stats: Option<crate::perf_report::recorder::Stats>,
                pick: fn(&crate::perf_report::recorder::Stats) -> f32| {
        stats.as_ref().map_or(0., pick)
    };
    SecondSample {
        t,
        frames: s.frame.map_or(0, |f| f.n),
        frame_p50: stat(s.frame, |f| f.p50),
        frame_p95: stat(s.frame, |f| f.p95),
        frame_p99: stat(s.frame, |f| f.p99),
        frame_max: stat(s.frame, |f| f.max),
        main_p50: stat(s.main, |f| f.p50),
        main_p95: stat(s.main, |f| f.p95),
        phases: s.phases_mean,
        outside: s.outside_mean,
        render: s.render_total.map(|r| r.mean),
        gpu: s.gpu.map(|g| g.mean),
        hitches: s.hitches,
        chunks: s.chunks,
        backlog: s.backlog,
        entities: s.entities,
        visible_meshes: s.render_load.map_or(0, |r| r.visible_meshes),
        visible_triangles: s.render_load.map_or(0, |r| r.visible_triangles),
        rss_mib: s.rss_mib,
        cpu_busy: s.cpu_busy,
        cpu_game: s.cpu_game,
        render_distance: s.render_distance,
        state: s.state.to_string(),
        ui: s.ui.to_string(),
        position: s.player.map(|p| p.position.to_array()),
        speed: s.player.map_or(0., |p| p.speed),
        flying: s.player.is_some_and(|p| p.flying),
        rtt_ms: s.net.map(|n| n.rtt_ms),
        loss: s.net.map(|n| n.loss),
        server: s.server.as_ref().map(server_sample),
    }
}

fn server_sample(s: &ServerSecond) -> ServerSample {
    let ticks = s.fixed_ticks.or(s.tick_runs);
    ServerSample {
        ticks: s.ticks,
        tick_p50: ticks.map_or(0., |t| t.p50),
        tick_max: ticks.map_or(0., |t| t.max),
        busy: s.busy,
        slow_ticks: s.slow_ticks_count,
        chunks_loaded: s.chunks_loaded,
        generation_queue: s.generation_queue,
        generated_s: s.generated_s,
        read_s: s.read_s,
        sent_chunks_s: s.sent_chunks_s,
        mobs: s.mobs,
        players: s.clients,
        sent_kib_s: s.sent_kib_s,
    }
}

/// An event of the recorder as telemetry sends it; none for those it does not send.
/// How the recorder's event of a new session begins (`perf_report::sample_second`).
pub const SESSION_STATE: &str = "session: ";

fn event_kind(kind: &Recorded) -> Option<EventKind> {
    Some(match kind {
        Recorded::Hitch {
            frame,
            main,
            outside,
            render,
            main_scopes,
            systems,
            ..
        } => EventKind::Hitch {
            frame_ms: *frame,
            main_ms: *main,
            render_ms: *render,
            culprit: culprit(*frame, *main, outside, main_scopes, systems),
            top: top(main_scopes, systems),
        },
        Recorded::Mark => EventKind::Mark,
        // the name of the world or of the server, and its address: the header says the kind
        Recorded::State(to) if to.starts_with(SESSION_STATE) => return None,
        Recorded::State(to) => EventKind::State { to: to.clone() },
        Recorded::Setting(change) => EventKind::Setting {
            change: change.clone(),
        },
        Recorded::Window(change) => EventKind::Window {
            change: change.clone(),
        },
        Recorded::Report(_) => return None,
    })
}

/// A system that ran something of its own: not one that runs a schedule.
fn own(system: &&FrameSystem) -> bool {
    system.2 != Place::Wrapper && !is_wrapper(&system.0)
}

/// What made a hitch, by the rule of the report viewer (`tools/perf-viewer/analysis.js`): the
/// render when main waited for it and for the extract longer than it ran itself; else a timed
/// zone of main (the report's own aside) that took a quarter of the frame or more; else the
/// longest system of main that ran something of its own, else the longest one anywhere.
pub fn culprit(
    frame: f32,
    main: f32,
    outside: &[f32; OUTSIDE],
    main_zones: &[(&'static str, f32)],
    systems: &[FrameSystem],
) -> Culprit {
    if outside[0] + outside[1] > main {
        return Culprit::Render;
    }
    let zone = main_zones
        .iter()
        .filter(|(name, _)| !name.starts_with("report."))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((name, ms)) = zone {
        if *ms >= ZONE_SHARE * frame {
            return Culprit::Zone(name.to_string());
        }
    }
    let longest = |main_only: bool| {
        systems
            .iter()
            .filter(own)
            .filter(|s| !main_only || s.2.is_main())
            .max_by(|a, b| a.1.total_cmp(&b.1))
    };
    match longest(true).or_else(|| longest(false)) {
        Some(system) => Culprit::System(system.0.clone()),
        None => Culprit::Unknown,
    }
}

/// The zones of main and the systems that took the most of a hitch, longest first.
fn top(main_zones: &[(&'static str, f32)], systems: &[FrameSystem]) -> Vec<(String, f32)> {
    let mut top: Vec<(String, f32)> = main_zones
        .iter()
        .filter(|(name, _)| !name.starts_with("report."))
        .map(|(name, ms)| (name.to_string(), *ms))
        .chain(systems.iter().filter(own).map(|s| (s.0.clone(), s.1)))
        .collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    top.truncate(HITCH_TOP);
    top
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::perf_report::recorder::{EventKind as Rec, Frame, Stats, PHASES};
    use rustcraft_protocol::telemetry::{Build, Machine, SessionKind};
    use std::collections::BTreeMap;

    pub fn header() -> SessionHeader {
        SessionHeader {
            build: Build {
                version: "0.26.0".into(),
                commit: "abcdef1".into(),
                dirty: false,
                profile: "release".into(),
            },
            machine: Machine {
                os: "Linux".into(),
                cpu: "CPU".into(),
                cores: 8,
                ram_mib: 16_000,
                gpu: "GPU".into(),
                driver: String::new(),
                backend: "Vulkan".into(),
                display: None,
            },
            kind: SessionKind::Solo,
            realm: None,
            game: None,
            port: None,
            settings: BTreeMap::new(),
        }
    }

    fn second(recorder: &mut Recorder, t: f32, system_ms: f32) -> Second {
        let system = recorder.names.id("client::world::render::upload");
        recorder.places.insert(system, Place::Update);
        let zone = recorder.names.id("client.meshing");
        let pass = recorder.names.id("main_opaque_pass_3d");
        let message = recorder.names.id("WorldUpdate");
        Second {
            t,
            state: "Game",
            ui: "Closed",
            frame: Stats::of(&mut [16., 17., 40.]),
            main: Stats::of(&mut [8., 9., 30.]),
            systems: vec![(system, system_ms, 60, system_ms / 10.)],
            scopes: vec![(zone, 2., 3, 1.)],
            passes: vec![(pass, 3., 0.5)],
            messages: vec![(message, 4)],
            render_distance: 16,
            ..Default::default()
        }
    }

    fn hitch(main: f32, outside: [f32; OUTSIDE], zones: Vec<(&'static str, f32)>) -> Rec {
        Rec::Hitch {
            frame: 100.,
            main,
            phases: [0.; PHASES],
            outside,
            render: 5.,
            scopes: vec![],
            main_scopes: zones,
            systems: vec![
                (
                    "bevy_ecs::FixedMain::run_fixed_main".into(),
                    90.,
                    Place::Fixed,
                ),
                ("client::portal::portal_image".into(), 60., Place::Update),
                ("bevy_render::prepare_windows".into(), 70., Place::Render),
            ],
        }
    }

    #[test]
    fn a_batch_holds_the_seconds_the_events_and_the_minute_and_nothing_twice() {
        let mut recorder = Recorder::new();
        recorder.push_event(0.2, Rec::State("before the session".into()));
        let mut session = Session::new(Uuid::new_v4(), &recorder, 10., 1_000, header());
        let s = second(&mut recorder, 11., 5.);
        recorder.push_second(s);
        recorder.push_event(11.5, Rec::Mark);
        recorder.push_event(11.6, hitch(80., [1., 2., 0.], vec![]));
        recorder.push_event(11.7, Rec::Report("not sent".into()));
        let s = second(&mut recorder, 12., 7.);
        recorder.push_second(s);
        session.pull(&recorder);

        let batch = session.batch(&recorder.names.list, &recorder.places, false);
        assert_eq!(batch.seq, 0);
        assert!(batch.header.is_some());
        let times: Vec<f32> = batch.seconds.iter().map(|s| s.t).collect();
        assert_eq!(times, [1., 2.]);
        assert_eq!(batch.seconds[0].frames, 3);
        assert_eq!(batch.seconds[0].frame_max, 40.);
        assert_eq!(batch.seconds[0].state, "Game");
        assert_eq!(batch.events.len(), 2, "{:?}", batch.events);
        assert_eq!(batch.events[0].kind, EventKind::Mark);
        assert!((batch.events[0].t - 1.5).abs() < 1e-4);
        let minute = &batch.minutes[0];
        assert_eq!(minute.t, 0.);
        assert_eq!(minute.systems[0].name, "client::world::render::upload");
        assert_eq!(minute.systems[0].place.as_deref(), Some("update"));
        assert_eq!(minute.systems[0].total_ms, 12.);
        assert_eq!(minute.systems[0].runs, 120);
        assert_eq!(minute.systems[0].max_ms, 0.7);
        assert_eq!(minute.zones[0].name, "client.meshing");
        assert_eq!(minute.passes.len(), 2);
        assert_eq!(minute.messages, [("WorldUpdate".to_string(), 8)]);

        // a second pull and batch take only what came after
        session.pull(&recorder);
        let empty = session.batch(&recorder.names.list, &recorder.places, false);
        assert_eq!(empty.seq, 1);
        assert!(empty.header.is_none());
        assert!(empty.seconds.is_empty() && empty.events.is_empty() && empty.minutes.is_empty());

        let s = second(&mut recorder, 13., 1.);
        recorder.push_second(s);
        recorder.push_event(13.2, Rec::Setting("fov: 70 -> 90".into()));
        session.pull(&recorder);
        let last = session.batch(&recorder.names.list, &recorder.places, true);
        assert_eq!(last.seconds.len(), 1);
        assert_eq!(last.seconds[0].t, 3.);
        assert_eq!(last.minutes[0].t, 2.);
        assert_eq!(last.minutes[0].systems[0].total_ms, 1.);
        assert_eq!(last.events.len(), 1);
        assert!(last.ended);
    }

    #[test]
    fn the_change_that_began_the_session_is_its_own() {
        let mut recorder = Recorder::new();
        recorder.push_event(3., Rec::State("long ago".into()));
        recorder.push_event(9.8, Rec::State("game state PreGameLoading".into()));
        let mut session = Session::new(Uuid::new_v4(), &recorder, 10., 0, header());
        session.pull(&recorder);
        let batch = session.batch(&[], &HashMap::new(), false);
        assert_eq!(
            batch.events.iter().map(|e| &e.kind).collect::<Vec<_>>(),
            [&EventKind::State {
                to: "game state PreGameLoading".into()
            }]
        );
    }

    #[test]
    fn a_hitch_is_named_after_the_render_a_zone_or_a_system() {
        let mut recorder = Recorder::new();
        let mut session = Session::new(Uuid::new_v4(), &recorder, 0., 0, header());
        // main waited for the render thread and the extract longer than it ran
        recorder.push_event(1., hitch(20., [50., 25., 5.], vec![]));
        // a zone of main took a quarter of the frame; the report's own aside is not one
        recorder.push_event(
            2.,
            hitch(
                90.,
                [1., 1., 1.],
                vec![("report.frame", 99.), ("client.meshing.requests", 30.)],
            ),
        );
        // no zone took enough: the longest system of main, not the schedule's runner, nor the
        // render world's
        recorder.push_event(3., hitch(90., [1., 1., 1.], vec![("client.small", 3.)]));
        session.pull(&recorder);
        let culprits: Vec<Culprit> = session
            .batch(&[], &HashMap::new(), false)
            .events
            .into_iter()
            .map(|e| match e.kind {
                EventKind::Hitch { culprit, .. } => culprit,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            culprits,
            [
                Culprit::Render,
                Culprit::Zone("client.meshing.requests".into()),
                Culprit::System("client::portal::portal_image".into()),
            ]
        );
        assert_eq!(culprit(50., 40., &[1., 1., 1.], &[], &[]), Culprit::Unknown);
    }

    #[test]
    fn a_hitch_names_what_took_the_most_of_it() {
        let Rec::Hitch {
            main_scopes,
            systems,
            ..
        } = hitch(
            90.,
            [0.; OUTSIDE],
            vec![("client.meshing", 30.), ("report.frame", 99.)],
        )
        else {
            unreachable!()
        };
        assert_eq!(
            top(&main_scopes, &systems),
            [
                ("bevy_render::prepare_windows".to_string(), 70.),
                ("client::portal::portal_image".to_string(), 60.),
                ("client.meshing".to_string(), 30.),
            ]
        );
    }

    #[test]
    fn the_world_or_server_of_a_session_is_never_named() {
        let named = Recorded::State(format!("{SESSION_STATE}server \"Ann's\" (1.2.3.4)"));
        assert_eq!(event_kind(&named), None);
        assert_eq!(
            event_kind(&Recorded::State("game state Game".into())),
            Some(EventKind::State {
                to: "game state Game".into()
            })
        );
    }

    #[test]
    fn a_panic_ends_the_session_with_what_was_taken() {
        let mut recorder = Recorder::new();
        let mut session = Session::new(Uuid::new_v4(), &recorder, 0., 0, header());
        let s = second(&mut recorder, 1., 5.);
        recorder.push_second(s);
        recorder.push_frame(Frame::default());
        session.pull(&recorder);
        let batch = session.panic_batch("boom".into(), Some("client/src/main.rs:1".into()));
        assert!(batch.ended);
        assert_eq!(batch.seconds.len(), 1);
        assert!(batch.minutes.is_empty());
        assert!(matches!(
            &batch.events[..],
            [EventSample { t, kind: EventKind::Panic { message, .. } }] if *t == 1. && message == "boom"
        ));
    }

    #[test]
    fn a_batch_of_a_busy_minute_stays_small() {
        let mut recorder = Recorder::new();
        let mut session = Session::new(Uuid::new_v4(), &recorder, 0., 0, header());
        for t in 1..=60 {
            let mut s = second(&mut recorder, t as f32, 1.);
            for i in 0..1500 {
                let id = recorder
                    .names
                    .id(&format!("bevy_render::system_number_{i}"));
                s.systems.push((id, 0.1, 60, 0.01));
            }
            recorder.push_second(s);
            for i in 0..40 {
                recorder.push_event(t as f32 + i as f32 / 40., hitch(80., [0.; 3], vec![]));
            }
        }
        session.pull(&recorder);
        let batch = session.batch(&recorder.names.list, &recorder.places, false);
        assert_eq!(batch.minutes[0].systems.len(), MAX_SYSTEMS);
        assert_eq!(batch.events.len(), MAX_EVENTS);
        let bytes = serde_json::to_vec(&batch).unwrap().len();
        assert!(bytes < 512 * 1024, "{bytes} bytes");
    }
}
