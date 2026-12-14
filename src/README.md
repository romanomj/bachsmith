# src/

Rust workspace crates for the live Bachsmith application (Option A: Rust + Bevy, decided 2026-12-11 in [../docs/decisions.md](../docs/decisions.md)).

## Crate DAG

- `bachsmith-core`: Zero-OS/audio/GPU shared value types (`LaneId`, `AudioClockSnapshot`, `PadHitEvent`, `CalibrationOffsets`).
- `bachsmith-chart`: M3 `1.0-draft` chart & non-destructive `chart.overrides.json` loader, strict validator, and `songs/` auto-discovery.
- `bachsmith-midi`: M1 TD-07KV USB MIDI (`midir` + `rtrb`), configurable pad-to-lane mapping, deterministic capture/replay, and M7 calibration persistence.
- `bachsmith-gameplay`: 100% headless M4 gameplay engine (asymmetric forgiving hit windows, slow-down invariants, rolls, no-fail scoring, `RenderSnapshot`).
- `bachsmith-render`: M5 Bevy `0.20` + `bevy_vector_shapes 0.14` Vector Arcade TV renderer & visual prototype (added in M5).

See [../docs/interfaces/](../docs/interfaces/) and [../docs/chart-format.md](../docs/chart-format.md) for the exact contracts.
