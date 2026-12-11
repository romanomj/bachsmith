# Requirements (DRAFT)

Status: draft. Items marked **(decided 2026-12-10)** are decided; everything else is not final.

## Players

- **The drummer (player 1):** Roland TD-07KV electronic V-Drums kit, connected over USB MIDI.
- **The clarinetist (player 2):** mic input.

## Motivation

The drummer plays percussion in band and finds rote practice of classical band rhythms boring. Practice tracks help, but isn't fun. Bachsmith exists to make that practice fun.

## Game concept (decided 2026-12-10)

Space Invaders style, not a Guitar Hero / Clone Hero clone.

- Aliens descend and arrive about 1 second before each note hits.
- Each drum pad maps to a blaster in a column at the bottom.
- Correct hit (in time, right pad): the alien gets blasted away.
- Miss: the alien crashes into the ground, causing a small amount of visual damage.

## Visuals

Very appealing, expressive, and beautiful: something anyone would want to watch. Doesn't have to be state-of-the-art graphics.

## Scoring and failure (decided 2026-12-10)

- No-fail: the player can never fail or get a game over.
- Scores can be low and serve as a measure of progress.

## Inputs

### Drum kit
- Roland TD-07KV over USB MIDI.
- Roughly 8 inputs: kick, snare (head + rim), 3 toms, hi-hat (open/closed via pedal), crash, ride.
- Pad-to-lane mapping must be configurable.

### Song
- An audio file (mp3, wav, or whatever works).
- Pre-analyzed offline (not real-time) into a dynamic note track (the chart) **(decided 2026-12-10)**.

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

## Non-goals (for now)

- Chords and polyphony.
- Real-time song analysis.
- Fail states.

## Hypotheses to test (NOT decisions)

- Charting from sheet music plus audio (leading direction): optical music recognition of the percussion part, unrolling repeats/codas, then aligning to the recording. See [spike 001](spikes/001-sheet-music-to-chart.md).
- Backup, drum side of song analysis: drum stem separation (for example Demucs) plus onset detection, with hits classified by frequency band (kick, snare, hi-hat).
- Single-note pitch detection is feasible; polyphony is much harder.

## Risks

- **Concert band audio is hard to auto-chart.** The percussion is buried under the winds, and it's often snare, bass drum, cymbals, and maybe timpani or mallets, not a drum kit. Stem separation tools like Demucs are trained mostly on pop and rock. Plan for a chart correction/editing pass, or a second note source (for example a percussion sheet music PDF or MIDI), from the start.
- **Lane count vs. inputs.** About 8 kit inputs means about 8 columns if mapped one-to-one, which can get cluttered.
