# Roadmap (DRAFT)

Phase 1 (drums) milestones. Order and scope are proposals, not decisions; The project owner can reorder them. Each milestone should end with real artifacts.

Legend: **Parallel** = can run alongside other milestones once its prerequisites are met.

| Milestone | Depends on | Parallel? |
| --- | --- | --- |
| M0 Stack proposal + decision | none | no, comes first |
| M1 MIDI input spike | M0 | yes, with M2 and early visuals |
| M2 Charting spike | M0 | yes, with M1 and early visuals |
| M3 Chart format spec | M0; informed by M1/M2 | a draft can start with M1/M2 |
| M4 Vertical slice game | M0, M3 draft | no |
| M5 Visual polish | M4 | starts early as visual prototyping after M0 |
| M6 Song import flow | M2, M3 | yes, with M5 |
| M7 Calibration | M1, M4 | yes, with M5/M6 |

## M0: Stack proposal + decision

- **Goal:** Choose the platform and stack.
- **Deliverable:** 2 or 3 stack options with tradeoffs on MIDI input latency, audio playback sync, visuals capability, and cross-platform desktop support. Include a short recommendation, but don't start building on it.
- **Acceptance criteria:** Each option names the language, runtime or engine, MIDI library, audio playback approach, and rendering approach, with known risks. The project owner picks one.
- **Verify:** Proposal committed to `docs/`; The project owner's pick recorded as a dated entry in `docs/decisions.md`.
- **Stop here until the project owner picks.**

## M1: MIDI input spike (Parallel)

Brief: [spikes/002-midi-input.md](spikes/002-midi-input.md)

- **Goal:** Read hits from the TD-07KV over USB MIDI with accurate timestamps, and show the pad-to-lane mapping.
- **Acceptance criteria:**
  - Every pad and zone on the kit is detected and labeled, including hi-hat open/closed and pedal.
  - Each hit has a timestamp, note number, and velocity.
  - A configurable mapping from MIDI note to pad to lane is shown on screen or in output.
  - Latency from hit to event available is measured and reported.
- **Verify:** A capture log or MIDI recording replayed through the parser; a latency report with method described.

## M2: Charting spike (Parallel)

Brief: [spikes/001-sheet-music-to-chart.md](spikes/001-sheet-music-to-chart.md)

- **Goal:** Turn one real piece (percussion part scan + audio) into a timed chart, and compare against the audio-only backup path.
- **Acceptance criteria:**
  - Produces a chart file (draft format, see [chart-format.md](chart-format.md)).
  - Reports timing accuracy against a hand-checked reference, as the percentage of notes within a timing window.
  - Reports the same metrics for the audio-only path, if run.
- **Verify:** Chart file plus timing accuracy report, with the method and reference described.

## M3: Chart format spec

- **Goal:** Define the chart file that connects charting (M2, M6) to the game (M4).
- **Acceptance criteria:** Versioned format (JSON or similar) with song metadata, audio offset, and notes carrying time, lane, and source instrument. A schema or validator exists, with at least one example chart using synthetic data.
- **Verify:** Validator accepts the example and rejects malformed files.
- **Note:** A draft is needed early so M1, M2, and visuals can proceed in parallel. Finalize in M3 using what the spikes learn.

## M4: Vertical slice game

- **Goal:** Play one song end to end.
- **Acceptance criteria:**
  - Loads one song and its chart, plays the audio in sync with the chart.
  - Aliens descend and arrive about 1 second before each note.
  - Pads fire blasters in their mapped columns.
  - Hits within the timing window blast the alien; misses let it crash with small visual damage.
  - Wrong-pad hits don't count as hits.
  - No fail state. A score is shown at the end.
- **Verify:** Screen recording or screenshots of a full playthrough on the real kit, plus a log of hit/miss judgments.

## M5: Visual polish

- **Goal:** Visuals that are expressive and beautiful, and that anyone would want to watch.
- **Early prototyping (Parallel):** after M0, a visual prototype with fake chart data can explore art direction, alien descent, blasts, and crash damage without waiting for M1/M2.
- **Acceptance criteria:** The project owner reviews screenshots or a recording and approves the look. Damage from misses is visible but never punishing.
- **Verify:** Screenshots or recording reviewed by the project owner.

## M6: Song import flow

- **Goal:** Drop in audio plus an optional sheet scan and get a playable chart.
- **Acceptance criteria:**
  - Importing takes a few simple steps, in line with "pick a song, plug in, play".
  - Analysis runs offline.
  - There's a chart fix step for correcting wrong or missing notes and timing.
  - Source files stay local and out of git.
- **Verify:** Import a real piece from scratch and play it; count the steps.

## M7: Calibration

- **Goal:** Correct audio and MIDI latency offsets.
- **Acceptance criteria:** A simple calibration step measures the offset between heard audio and detected hits, stores it, and scoring uses it. Works across restarts.
- **Verify:** Calibration run, stored value, and before/after hit-timing comparison.
