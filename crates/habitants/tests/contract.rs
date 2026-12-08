//! What the users of the crate (the kit of the mini-games, the lobby's mod, the hub) count on,
//! through its public API only.

use std::collections::HashSet;

use rustcraft_habitants::clock::{self, DAY, EPOCH};
use rustcraft_habitants::speech::safety;
use rustcraft_habitants::{
    by_id, by_name, classify, compose, is_habitant_name, next_change, online_now, population,
    population_target, safe, should_speak, target_skill, Archetype, Change, Context, Lang, Mood,
    MoodEvent, SkillTuner, Trigger, BUILT_IN_SKIN_COUNT, POPULATION_SIZE,
};

#[test]
fn the_population_is_fixed_and_well_formed() {
    assert_eq!(population().len(), POPULATION_SIZE);
    let mut names = HashSet::new();
    for (index, p) in population().iter().enumerate() {
        assert_eq!(p.id as usize, index);
        assert!(names.insert(p.name.to_lowercase()));
        // The format of the hub's accounts, and the server's 16 characters.
        assert!((3..=16).contains(&p.name.len()), "{}", p.name);
        assert!(p
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        assert!(!p.name.to_lowercase().contains("bot"));
        // A name said in the chat passes the filter, and says nothing.
        assert!(safe(&p.name), "{}", p.name);
        assert!(!safety::has_banned_words(&p.name), "{}", p.name);
        assert!(p.skin >= 1 && p.skin < BUILT_IN_SKIN_COUNT);
        assert_eq!(by_id(p.id), Some(p));
    }
    assert!(is_habitant_name("zeyrox") && is_habitant_name("NYX"));
    assert!(!is_habitant_name("Bot Ada"));
    let french = population().iter().filter(|p| p.lang == Lang::Fr).count();
    assert!(french * 100 / POPULATION_SIZE >= 82, "{french}");
}

#[test]
fn a_habitant_knows_its_name_is_called() {
    for p in population() {
        assert_eq!(
            classify(&format!("{} ?", p.name), &p.name),
            Some(Trigger::Question),
            "{}",
            p.name
        );
    }
}

#[test]
fn a_day_of_presence_follows_the_people() {
    // Through a day, with a number of people that rises and falls, the server brings in and
    // sends away its habitants one at a time toward the target.
    let seed = 5;
    let mut current: Vec<u32> = Vec::new();
    let mut last_change = EPOCH;
    let mut changes_in_a_minute = 0;
    for minute in 0..(DAY / 60) {
        let now = EPOCH + 10 * 3600 + minute * 60;
        let people = [1, 4, 12, 20, 30, 15, 3][(minute / 210) as usize % 7];
        let target = online_now(now, &[], population_target(people), seed);
        let mut this_minute = 0;
        for second in (0..60).step_by(5) {
            if let Some(change) = next_change(&current, &target, last_change, now + second, seed) {
                match change {
                    Change::Join(id) => current.push(id),
                    Change::Leave(id) => current.retain(|c| *c != id),
                }
                last_change = now + second;
                this_minute += 1;
            }
        }
        changes_in_a_minute = changes_in_a_minute.max(this_minute);
        assert!(current.len() <= 8);
    }
    // Never more than one change in 45 seconds.
    assert!(changes_in_a_minute <= 2);
}

#[test]
fn a_conversation_with_a_habitant() {
    let p = by_name("Mathou").expect("Mathou");
    let mut mood = Mood::new(p, EPOCH + 15 * 3600);
    let mut context = Context {
        name: Some("lou_tchoupi"),
        count: None,
    };
    let trigger = classify("slt mathou", &p.name).expect("a greeting");
    assert_eq!(trigger, Trigger::Greeted);
    mood.on(MoodEvent::Greeted);
    let said = compose(p, &mood, trigger, &context, 3);
    assert!(!said.is_empty());
    mood.on(MoodEvent::Spoke);

    // "are you a bot?": a dodge or a joke, never a claim.
    let asked = classify("t'es un bot mathou ?", &p.name).expect("a question");
    assert_eq!(asked, Trigger::AskedIfBot);
    for seed in 0..50 {
        for line in compose(p, &mood, asked, &context, seed) {
            assert!(!safety::claims_human(&line.text), "{}", line.text);
        }
    }

    // A serious insistence: always an answer, and a plain one.
    let insisted = classify("non mais sérieux t'es une IA ?", &p.name).expect("an insistence");
    assert_eq!(insisted, Trigger::InsistedIfBot);
    assert!(should_speak(p, &mood, insisted, 30, 0.99));
    context.name = None;
    let said = compose(p, &mood, insisted, &context, 4);
    assert!(said[0].text.contains("IA"), "{}", said[0].text);
}

#[test]
fn the_level_of_a_game_is_set_and_tuned() {
    let skills: Vec<f32> = (0..5)
        .map(|rank| target_skill(0.5, 0.8, 0.5, rank))
        .collect();
    let best = skills.iter().cloned().fold(0.0, f32::max);
    let worst = skills.iter().cloned().fold(1.0, f32::min);
    assert!(best > 0.6 && worst < 0.35, "{skills:?}");
    assert!(skills.iter().all(|s| *s <= 0.8));
    let mut tuner = SkillTuner::default();
    tuner.after_round(10, 0);
    assert!(tuner.skill(0.5, 0.8, 0.5, 2) > target_skill(0.5, 0.8, 0.5, 2));
}

#[test]
fn every_archetype_has_its_habits_and_tics() {
    for archetype in Archetype::ALL {
        assert!(!archetype.tics().is_empty());
        let habits = archetype.habits();
        assert!(habits.afk_minutes.0 <= habits.afk_minutes.1);
    }
    assert_eq!(Archetype::Tryhard.habits().leaves_after_losses, Some(2));
    assert!(clock::paris_hour_of_week(EPOCH) < 24);
}
