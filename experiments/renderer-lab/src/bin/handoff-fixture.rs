//! Native snapshots of the same deterministic fixture used by the WASM viewer.
use pigeoncoop_renderer_lab::handoff::{sample, Scenario, DURATION_MS};

fn main() {
    if std::env::args().any(|arg| arg == "--terminal") {
        println!("{}", sample(1140, Scenario::Normal, false).terminal());
        return;
    }
    let mut rows = Vec::new();
    for (name, scenario) in [
        ("normal", Scenario::Normal),
        ("stale", Scenario::Stale),
        ("cancelled", Scenario::Cancelled),
        ("superseded", Scenario::Superseded),
    ] {
        for reduced in [false, true] {
            for t in (0..=DURATION_MS).step_by(10) {
                rows.push((name, reduced, sample(t, scenario, reduced)));
            }
        }
    }
    println!("{}", serde_json::to_string(&rows).unwrap());
}
