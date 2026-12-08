//! Prints what a few habitants would say on each trigger, as they would type it, with the delay
//! of each line: `cargo run --manifest-path crates/habitants/Cargo.toml --example chat [seed]`.

use rustcraft_habitants::{by_name, clock, compose, Context, Mood, Trigger};

fn main() {
    let seed: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let context = Context {
        name: Some("lou_tchoupi"),
        count: Some(3),
    };
    for name in [
        "Zeyrox",
        "Mathou",
        "tonio13",
        "lea_mp4",
        "pilouface",
        "sxmuel",
        "kevlar_92",
        "nyx",
    ] {
        let persona = by_name(name).expect("a figurehead");
        let mood = Mood::new(persona, clock::EPOCH + 20 * 3600);
        println!("== {name} ({})", persona.archetype.id());
        for trigger in Trigger::ALL {
            let lines = compose(persona, &mood, trigger, &context, seed);
            let said: Vec<String> = lines
                .iter()
                .map(|l| format!("[{:.1}s] {}", l.delay_ms as f32 / 1000.0, l.text))
                .collect();
            println!("  {trigger:?}: {}", said.join("  "));
        }
    }
}
