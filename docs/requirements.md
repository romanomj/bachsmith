# Requirements (DRAFT)

Status: draft. Items marked **(decided 2026-12-10)** are decided; everything else is not final.

## Players & Personas

- **The drummer (live player):** Plays on a Roland TD-07KV electronic V-Drums kit over USB MIDI, watching a Windows 11 PC connected to a TV. Needs near-zero setup: pick a song, plug in, play.
- **The song curator (out-of-band prep):** Prepares and imports charts ahead of time (offline tools or out-of-band AI transcription) into the local song library so the live app stays 100% local and friction-free.
- **Future players (deferred):** Clarinet / mic-input instruments are out of scope until drums v1 is complete and will likely use a separate game mode **(decided 2026-12-11)**.

## Motivation

The drummer plays percussion in band and finds rote practice of classical band rhythms boring. Practice tracks help, but isn't fun. Bachsmith exists to make that practice fun.

## Game concept (decided 2026-12-10)

Space Invaders style, not a Guitar Hero / Clone Hero clone.

- Aliens descend and arrive about 1 second before each note hits.
- Each drum pad maps to a blaster in a column at the bottom.
- Correct hit (in time, right pad): the alien gets blasted away.
- Miss: the alien crashes into the ground, causing a small amount of visual damage.

## Visuals

- **Vector Arcade aesthetic (decided 2026-12-11):** High-contrast, expressive, glowing vector graphics that look great on a living-room TV from behind the drum kit—something anyone would want to watch without needing heavy sprite pipelines.

## Scoring and failure (decided 2026-12-10, updated 2026-12-11)

- No-fail: the player can never fail or get a game over.
- Scores can be low and serve as a measure of progress.
- **Forgiving timing windows (decided 2026-12-11):** Tiered points awarded within ±300 ms; hits up to ~750 ms are still caught before being counted as a miss.

## Platform & Audio Routing (decided 2026-12-11)

- **Platform:** Windows 11 desktop first (cross-platform desktop later). Live app runs 100% locally at zero cost with no paid or external dependencies.
- **Display:** Connected to a TV alongside the drum kit (16:9 big-screen legibility).
- **Audio routing:** PC sends backing track audio to the TD-07KV (USB Audio or aux); the drummer wears headphones plugged into the TD-07KV. The game only plays the backing track (no PC drum audio synthesis needed).
- **Practice controls:** Pitch-preserving tempo slow-down in v1; section looping deferred unless trivial in the chosen stack.

## Inputs

### Drum kit
- Roland TD-07KV over USB MIDI.
- Roughly 8 inputs: kick, snare (head + rim), 3 toms, hi-hat, crash, ride.
- **Hi-hat easy mode (decided 2026-12-11):** Treat hi-hat as a single boolean hit regardless of pedal open/closed state.
- Simultaneous multi-pad hits are supported in Phase 1.
- Pad-to-lane mapping must be configurable.

### Song
- An audio file (mp3, wav, or whatever works).
- Pre-analyzed out-of-band (not real-time) into a dynamic note track (the chart) **(decided 2026-12-10, updated 2026-12-11)**. Out-of-band prep may use local tools or AI transcription, producing charts imported into the zero-cost local app.

### Percussion sheet music (optional second input)
- A scan or photo of the percussion part, sent separately from the audio.
- Leading hypothesis, not a decision: read it to get *what* to play, and use the audio to get *when*. To be proven by [spike 001](spikes/001-sheet-music-to-chart.md).

## Phases (current view, not locked)

### Phase 1: Drums
- MIDI input from the e-kit over USB.
- Auto-chart a song offline.
- Play along in the Space Invaders game with timing-window scoring, no-fail.

### Phase 2: Mic
- Single-note pitch detection for clarinet with good mics.

### Phase 3: Other instruments
- Only if it keeps working.

## Experience requirement

Minimal setup. Pick a song, get a chart, plug in, play.

## Non-goals (for v1)

- Clarinet / mic input and pitched instruments (deferred to a separate future game mode; drums-only until v1 ships).
- Real-time / on-the-fly song analysis.
- Fail states.
- Paid or cloud runtime dependencies in the live app.

## Hypotheses to test (NOT decisions)

- Charting from sheet music plus audio (leading direction): optical music recognition of the percussion part, unrolling repeats/codas, then aligning to the recording. See [spike 001](spikes/001-sheet-music-to-chart.md).
- Backup, drum side of song analysis: drum stem separation (for example Demucs) plus onset detection, with hits classified by frequency band (kick, snare, hi-hat).
- Single-note pitch detection is feasible; polyphony is much harder.

## Risks

- **Concert band audio is hard to auto-chart.** The percussion is buried under the winds, and it's often snare, bass drum, cymbals, and maybe timpani or mallets, not a drum kit. Stem separation tools like Demucs are trained mostly on pop and rock. Plan for a chart correction/editing pass, or a second note source (for example a percussion sheet music PDF or MIDI), from the start.
- **Lane count vs. inputs.** About 8 kit inputs means about 8 columns if mapped one-to-one, which can get cluttered.
