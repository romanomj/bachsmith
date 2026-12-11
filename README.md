# Bachsmith

A music practice game with the look and feel of Space Invaders: aliens descend toward blaster columns at the bottom, and the player hits drum pads in time to blast them away. None of Clone Hero's setup pain.

**Core loop:** pick a song, get a chart, plug in, play.

## Game concept

- Aliens descend and arrive about 1 second before each note hits.
- Each drum pad maps to a blaster in a column at the bottom (mapping configurable).
- Correct hit: the alien gets blasted away.
- Miss: the alien crashes into the ground and causes small visual damage.
- No-fail: the player can never fail. Scores can be low and measure progress.
- Visuals: very appealing, expressive, and beautiful; not necessarily state of the art.

## How it works

1. Drop in a practice song (an audio file: mp3, wav, or whatever works), optionally with a scan of the percussion sheet music.
2. Pre-analyze it offline (not real-time).
3. Auto-generate a note or hit track (the chart).
4. Map instrument input to the chart.
5. Play along.
6. Get scored.

It's also a low-risk sandbox for experimenting with AI building and orchestration.

## Phases (current view, not locked)

1. **Drums:** MIDI input from the Roland TD-07KV electronic V-Drums kit over USB, auto-chart a song offline, play along with timing-window scoring.
2. **Mic input:** single-note pitch detection for clarinet with good mics.
3. **Other instruments,** if it keeps working.

## Docs

- [AGENTS.md](AGENTS.md): brief and rules for coding agents (start here if you're building)
- [Roadmap](docs/roadmap.md): milestones, acceptance criteria, parallel work
- [Requirements (draft)](docs/requirements.md)
- [Decision log](docs/decisions.md)
- [Open questions](docs/open-questions.md)
- [Chart format (draft)](docs/chart-format.md)
- [Spikes](docs/spikes/): [001 sheet music to chart](docs/spikes/001-sheet-music-to-chart.md), [002 MIDI input](docs/spikes/002-midi-input.md)

## Status

Pre-architecture. No stack chosen yet. Scaffolding and direction are ready for the build; the first step is M0, a stack proposal for the project owner to pick from.

## Contributing setup

One-time, before your first commit: `pip install pre-commit && pre-commit install` (or use `pipx install pre-commit`). This installs secret-scanning and file-size checks that run on every commit.

See [SECURITY.md](SECURITY.md) for reporting security issues.

License: MIT, see LICENSE.
