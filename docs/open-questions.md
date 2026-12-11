# Open questions

## Resolved 2026-12-11 (see decisions.md)

- [x] **Scope:** Drums-only until v1 is complete; mic/clarinet deferred to a separate future game mode. Simultaneous multi-pad drum hits are supported.
- [x] **Platform & display:** Windows 11 desktop first (cross-platform later), connected to a TV + drum kit.
- [x] **Runtime cost vs. song prep:** Live app is 100% local, zero cost, no external dependencies. Out-of-band song prep may use offline tools or AI transcription to produce charts imported into the local library.
- [x] **Audio routing:** PC sends backing track to TD-07KV (USB Audio / aux); drummer wears headphones on the TD-07KV. Game plays backing track only.
- [x] **Practice controls:** Pitch-preserving slow-down in v1; A-B looping deferred unless trivial.
- [x] **Hi-hat handling:** Easy mode — boolean hit regardless of open/closed pedal state.
- [x] **Scoring forgiveness:** Points awarded within ±300 ms; up to ~750 ms before counted as a miss.
- [x] **Visual direction:** Vector Arcade.
- [x] **Stack and language (M0):** Option A — Rust + Bevy (`midir` + `cpal`/`symphonia`/`rubato` + `Signalsmith Stretch` + `bevy_vector_shapes`). See [m0-stack-proposal.md](m0-stack-proposal.md) and [decisions.md](decisions.md).
- [x] **Audio file formats:** MP3, WAV, OGG, FLAC natively decoded via `symphonia` + resampled to WASAPI endpoint rate via `rubato`.

## Open (design & M0–M4)

- [ ] **Charting direction (hypothesis, pending spike 001):** leading idea is sheet music + audio: optical music recognition (e.g. Audiveris, oemer) or out-of-band AI transcription of the percussion part to MusicXML, unroll repeats/codas into a linear timeline, then align to the recording (beat tracking / DTW) since live band tempo drifts. Manual fix in MuseScore as cheap fallback. Audio-only drum detection stays the backup path. Not a decision until [spike 001](spikes/001-sheet-music-to-chart.md) reports on a real piece.
- [ ] **Lane count vs. ~8 kit inputs:** dynamic columns per song (e.g. 2–3 lanes for sparse concert parts, up to 5–6+ for full kit) vs. fixed kit columns; kick as a ground shockwave vs. its own blaster column.
- [ ] **Concert part to kit pads:** how concert instruments (bass drum, snare, crash cymbals, auxiliary) map to kit pads/lanes, and whether snare rolls need a sustained/rapid-fire target type in M3.
- [ ] **Exact scoring curve inside ±300 ms and 300–750 ms catch window:** tier breakdown, nearest-unmatched-note resolution when notes are closer than 750 ms apart, and whether alien spawn lookahead (~1s default) is user-configurable.
- [ ] **Chart correction:** how a chart gets fixed when auto-charting gets a concert band recording wrong? Manual editor, overlay file, MuseScore round-trip, or combination?
- [ ] **Hands-free TV UI navigation:** whether song pick / start / replay can be driven from drum pads or keyboard/gamepad without a mouse.
- [ ] **Latency and calibration (M7):** audio/visual sync offset calibration for TV HDMI display + USB Audio to TD-07KV.

## Public repo (2026-12-10)

- [x] **License:** MIT (decided 2026-12-10, see decisions.md).
