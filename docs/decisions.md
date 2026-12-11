# Decision log

Each entry records:
- **Date:** when it was decided (YYYY-MM-DD)
- **Decision:** what was decided
- **Why:** the reason
- **Rejected:** alternatives considered and turned down

Newest entries go at the bottom.

---

## 2026-12-10: Repo is private under romanomj (Superseded 2026-12-10)

- **Decision:** The Bachsmith repo lives under the romanomj GitHub account and is private.
- **Why:** Personal project; private by default.
- **Rejected:** Public repo.

## 2026-12-10: Phase order drums, then clarinet mic, then others (working view, not locked)

- **Decision:** Phase 1 drums (USB MIDI), phase 2 clarinet (mic), phase 3 other instruments. Working view only.
- **Why:** E-kit USB MIDI is the easy input half, so the song-analysis side can be tested first.
- **Rejected:** None yet.

## 2026-12-10: No stack or architecture chosen yet

- **Decision:** No stack, language, or architecture picked.
- **Why:** Architecture will be planned separately and recorded here when picked. Confirmed 2026-12-10 that no architecture or plan exists yet (blank page).
- **Rejected:** None yet.

## 2026-12-10: Game concept is Space Invaders style

- **Decision:** Space Invaders-style game. Aliens descend and arrive about 1 second before each note hits. Each drum pad maps to a blaster in a column at the bottom. A correct hit blasts the alien away; a miss lets the alien crash into the ground, causing small visual damage.
- **Why:** More creative, and more fun to watch, than a scrolling note highway.
- **Rejected:** A Guitar Hero / Clone Hero clone.

## 2026-12-10: No-fail; scores measure progress

- **Decision:** The player can never fail. Scores can be low and serve as a progress measure.
- **Why:** Practice motivation, not punishment.
- **Rejected:** Fail states (game over).

## 2026-12-10: Song analysis is offline pre-processing

- **Decision:** The song (audio file: mp3, wav, or whatever works) is pre-analyzed offline into a dynamic note track. Real-time analysis is not required.
- **Why:** Offline is simpler and can produce higher-quality charts.
- **Rejected:** On-the-fly analysis as a requirement.

## 2026-12-10: Build with Gemini + Antigravity, swarming multiple agents

- **Decision:** The build will be done with Google Gemini and Antigravity (Google's agentic IDE), running multiple agents in parallel ("swarming").
- **Why:** Experiment with multi-agent AI building; the project doubles as an AI-orchestration sandbox.
- **Rejected:** None recorded (Claude remains an option).

## 2026-12-10: Repo is public (supersedes the earlier private-repo entry)

- **Decision:** The romanomj/bachsmith repo is public.
- **Why:** The maintainer's choice to share openly.
- **Guardrails:** Privacy pass to remove personal references; secret scanning (pre-commit hooks and a CI secret scan); songs, audio, and sheet music scans excluded from git.
- **Rejected:** Keeping it private.

## 2026-12-10: License is MIT

- **Decision:** The code is licensed under MIT (LICENSE file added when the repo was created).
- **Why:** Simplest permissive license; fits a personal sandbox project with no commercial plans.
- **Rejected:** Apache-2.0 (patent grant is overkill here), GPL (copyleft not needed).

## 2026-12-11: Drums-only focus until v1 is complete (separate game modes later)

- **Decision:** Focus exclusively on drums (Phase 1) until a complete, working product ships. Defer clarinet and other mic-input instruments; future pitched/mic instruments will likely use a separate game mode rather than forcing a single shared mode with drums. Simultaneous multi-pad drum hits are supported in Phase 1.
- **Why:** Keeps v1 architecture clean and avoids contorting drum gameplay around monophonic pitch detection.
- **Rejected:** Designing a unified drums + mic-pitch game mode upfront.

## 2026-12-11: Windows 11 primary desktop target, TV + drumset living-room setup

- **Decision:** Target Windows 11 desktop first (with cross-platform desktop as a possible later goal). The live application must run 100% locally at zero cost with no external/paid dependencies, designed for big-screen TV readability connected alongside the drum kit.
- **Why:** Matches the actual practice setup (PC connected to a TV and the Roland TD-07KV) with zero recurring cost or network fragility.
- **Rejected:** Web-hosted or cloud-dependent live runtime; multi-OS parity as a v1 blocker.

## 2026-12-11: Two-persona split — out-of-band song prep vs. zero-setup live app

- **Decision:** Separate song preparation (out-of-band charting/transcription, which may use AI or offline tools and pre-populate the local song library) from live play (zero-setup local app: pick a song, plug in, play). On-the-fly chart generation is deferred to the far future.
- **Why:** Preserves a frictionless experience for the drummer while allowing flexible, higher-accuracy chart creation for difficult concert band recordings.
- **Rejected:** Requiring fully automated in-app on-the-fly chart generation in v1.

## 2026-12-11: Audio routing — PC plays backing track into TD-07KV; headphones on kit

- **Decision:** The PC sends only the backing track audio into the TD-07KV (via USB Audio or aux), and the drummer wears headphones plugged into the TD-07KV module. The game does not need to synthesize or play drum kit audio.
- **Why:** Gives zero-latency drum sound directly from the TD-07KV hardware and removes low-latency drum-sample synthesis from the PC audio engine requirements.
- **Rejected:** PC-synthesized drum audio playback through PC/TV speakers.

## 2026-12-11: Tempo slow-down in v1; section looping deferred

- **Decision:** Support pitch-preserving playback slow-down in v1 for practicing difficult passages. Defer A-B section looping unless it is trivial to support in the chosen stack.
- **Why:** Slowing down tricky concert band rhythms is high-value for practice; looping can wait unless essentially free.
- **Rejected:** Fixed 100% tempo only in v1.

## 2026-12-11: Easy-mode boolean hi-hat and forgiving ±300 ms / 750 ms scoring

- **Decision:** Treat the hi-hat in easy mode as a single boolean hit regardless of pedal open/closed state. Score hits with generous forgiveness: tiered points awarded within ±300 ms, and hits up to ~750 ms still count without triggering a crash miss.
- **Why:** Keeps practice encouraging and fun while lowering cognitive/technical friction for the player.
- **Rejected:** Strict rhythm-game timing windows and mandatory open/closed hi-hat differentiation in v1.

## 2026-12-11: Visual aesthetic is Vector Arcade

- **Decision:** Adopt a glowing Vector Arcade visual direction for the Space Invaders gameplay and TV display.
- **Why:** Expressive, high-contrast, crisp at TV viewing distance, and achievable without heavy bespoke sprite production.
- **Rejected:** Traditional raster pixel art or photorealistic 3D.

## 2026-12-11: M0 Stack — Option A (Rust Native Stack with Bevy)

- **Decision:** Build the live Bachsmith application (`src/`) on **Option A: Rust Native Stack** — Rust (stable) + **Bevy** (pinned current release series, `bevy_audio` disabled) + **`bevy_vector_shapes`** (SDF antialiased Vector Arcade rendering with DX12 flip-model `Camera2d` + `Hdr` + `Bloom`), **`midir`** (WinMM callback-thread QPC timestamped USB MIDI + lock-free `rtrb` queue), **`cpal`** (`Apache-2.0`, WASAPI shared-mode selectable output device), **`symphonia`** (`MPL-2.0`, pure-Rust MP3/WAV/OGG/FLAC) + **`rubato`** resampling into pre-decoded in-memory `f32` PCM, and **`Signalsmith Stretch`** (`MIT`, via `ssstretch`/`cxx`) for pitch-preserving 0.5x–1.0x slow-down. Offline charting scripts (`tools/`) remain decoupled and free to use Python/CLI/AI workflows via the `songs/<piece>/` file contract. See [m0-stack-proposal.md](m0-stack-proposal.md).
- **Why:** Fastest path to crisp 4K TV Vector Arcade HDR bloom without hand-rolling a bloom pipeline, zero-GC rhythm timing determinism, clean MIT-compatible audio/time-stretch licensing without OS codec or Windows "N" gaps, portable low-friction Windows 11 builds, free cross-platform desktop path later, and Cargo workspace compile-time boundaries ideal for parallel multi-agent development.
- **Rejected:** Option A-Lite (raw `wgpu` + `winit`, more rendering boilerplate before M4), Option B (C# .NET 10 + MonoGame, manual HLSL/MGCB bloom, archived SharpDX `WindowsDX` swap chain, GC discipline, Windows-coupled audio), Option C (C++20 + SDL3, highest boilerplate and AI-swarming friction), plus excluded WebMIDI/Tauri/Godot/Python/GPL Rubber Band options.
