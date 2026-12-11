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
