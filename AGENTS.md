# AGENTS.md: brief for coding agents

This is the source of truth for any agent working on Bachsmith, including Gemini and Antigravity agents running in parallel. If another instruction file disagrees with this one, this one wins.

## What this is

A music practice game in the spirit of Space Invaders. Aliens descend toward blaster columns at the bottom, and the player hits drum pads on a Roland TD-07KV electronic kit (USB MIDI) in time to blast them away. The player can never fail; scores measure progress.

**Core loop: pick a song, plug in, play.** Setup has to stay close to zero. Anything that adds setup pain works against the goal.

## Read first

1. [README.md](README.md): what the game is.
2. [docs/requirements.md](docs/requirements.md): what's decided and what's open.
3. [docs/decisions.md](docs/decisions.md): dated log of decisions. Don't contradict it without the maintainer's say-so.
4. [docs/roadmap.md](docs/roadmap.md): milestones, acceptance criteria, and what can run in parallel.

Also useful: [docs/open-questions.md](docs/open-questions.md), [docs/chart-format.md](docs/chart-format.md), [docs/spikes/](docs/spikes/).

## Hard rules

1. **This repo is public.** Everything written in it is public, including commit messages, branch names, issues, PR text, screenshots, and logs. Write accordingly.
2. **Privacy.** Never commit personal information about anyone: names, ages, school, teachers, location, contact details, account names, or anything else identifying. Refer to players as "the drummer" and "the clarinetist", or "player 1" and "player 2", or simply "the player".
3. **No secrets.** Never commit secrets, API keys, tokens, passwords, credentials, private keys, or `.env` files. Don't paste them into issues, PRs, logs, or screenshots either.
4. **No copyrighted material.** Never commit copyrighted songs, audio, sheet music scans, or recordings. They stay local in `songs/`, which is gitignored except for its README. Don't commit generated charts that embed audio or personal file names either; check before adding.
5. **Run pre-commit before committing.** Set it up once with `pip install pre-commit && pre-commit install` (see README). If a hook fails, fix the cause; don't bypass it with `--no-verify`.
6. **If a secret is ever committed, stop and tell the maintainer.** It needs rotating. Don't try to rewrite published history yourself.
7. **Stack is not chosen.** Don't pick a language, framework, engine, or library on your own. The first build agent proposes 2 or 3 stack options with tradeoffs (MIDI input latency, audio sync, visuals, cross-platform desktop) and stops for the project owner to pick. The pick is recorded in `docs/decisions.md`. Until then, `src/` stays empty.
8. **Record decisions.** Every real decision gets a dated entry at the bottom of `docs/decisions.md`: date, decision, why, rejected. Hypotheses and suggestions are not decisions; put them in `docs/open-questions.md`.
9. **Real artifacts over claims.** Work in small, verified steps. "Done" means something you can show: a running demo, test output, screenshots, or a report file. Say what was verified and how, and say plainly what wasn't.
10. **No cost, no accounts, no publishing.** Don't add paid services or APIs, create accounts, tokens, or app registrations, or publish releases or packages. Ask the maintainer first.
11. **Don't delete history.** Never force-push, rewrite shared branches, or delete branches you didn't create.

## Parallel work (swarming)

- One milestone or workstream per agent.
- Each agent works on its own branch, named `<milestone>-<short-name>` (for example `m1-midi-input`).
- Before parallel coding starts, agree module boundaries and interfaces in docs (chart format, hit event shape, mapping config) and commit them. Later milestones build against those interfaces, not against each other's in-progress code.
- Don't edit another workstream's files. If you must, note it in your PR description and in the file if it changes an interface.
- Small PRs, one concern each. Rebase or merge from main often.
- Anything shared (docs, config, the chart format) changes through its own small PR, not buried inside a feature PR.
- Don't mark your own milestone done. Report the evidence and let review decide.

## Parallel-safe starting points

After M0 (stack picked) and the M3 interface drafts: M1 (MIDI input spike), M2 (charting spike), and early visual prototyping can run at the same time. See [docs/roadmap.md](docs/roadmap.md).

## Definition of done (per change)

- Meets the acceptance criteria of its milestone or task.
- Verified with a real artifact: command output, test results, screenshot, or demo recording, linked or attached.
- Tests or a repeatable check exist for behavior that could silently break.
- Docs updated if behavior, interfaces, or setup changed.
- Any decision made is logged in `docs/decisions.md`.
- Privacy and secret check passed: no personal information, secrets, song files, or scans committed; pre-commit hooks pass.
- PR description says what changed, what's verified, and what's still open.
