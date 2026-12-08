//! Prints the population of the habitants, one persona a line:
//! `cargo run --manifest-path crates/habitants/Cargo.toml --example population`.

fn main() {
    for p in rustcraft_habitants::population() {
        let t = p.traits;
        println!(
            "{:>3} {:<16} {:<10} {:?} skin {:>2} level {:>2} (+{:.1}/week) skill {:.2} talk {:.2} tilt {:.2}",
            p.id,
            p.name,
            p.archetype.id(),
            p.lang,
            p.skin,
            p.base_level,
            p.level_gain as f32 / 100.0,
            t.skill,
            t.talkativeness,
            t.tilt_proneness,
        );
    }
}
