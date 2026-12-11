# Spike 002: TD-07KV MIDI input (M1)

Self-contained brief. Read [../../AGENTS.md](../../AGENTS.md) first.

## Goal

Prove that hits from the Roland TD-07KV electronic kit can be read over USB MIDI with accurate timestamps, identified by pad and zone, and mapped to lanes. Measure latency.

## Inputs

- The TD-07KV connected over USB to the computer running the spike.
- Someone hitting each pad and zone in a known order.

If the kit isn't available to the agent, write the capture tool and a replay mode that reads a recorded MIDI file or log, and report that hardware verification is pending.

## Default MIDI note map (Roland TD-07)

From Roland's support page "TD-07: Default MIDI Note Map". These are defaults; note numbers can be changed per kit on the module (KIT EDIT, MIDI NOTE), so confirm on the actual kit.

| Pad / zone | Note |
| --- | --- |
| Kick | 36 |
| Snare head | 38 |
| Snare rim | 40 |
| Snare cross-stick | 37 |
| Tom 1 | 48 |
| Tom 2 | 45 |
| Tom 3 | 43 |
| Hi-hat open, bow | 46 |
| Hi-hat open, edge | 26 |
| Hi-hat closed, bow | 42 |
| Hi-hat closed, edge | 22 |
| Hi-hat pedal (foot close) | 44 |
| Crash 1 bow | 49 |
| Crash 1 edge | 55 |
| Crash 2 bow | 57 |
| Crash 2 edge | 52 |
| Ride bow | 51 |
| Ride edge | 59 |
| Ride bell | 53 |

The TD-07KV kit has one crash, so expect Crash 1 notes; confirm which.

### Hi-hat pedal

- The pedal sends Control Change **CC4** (foot controller). Roland's TD-07 MIDI implementation lists values 0 to 90, from open to closed. CC4 is also sent just before a hi-hat note-on to report pedal position.
- The module picks open vs closed hi-hat notes based on pedal position. So open/closed can be read from the note number, and CC4 gives continuous position if needed.
- Verify all of this empirically.

## Capture empirically

1. List MIDI input ports and pick the TD-07.
2. Log every raw message with a high-resolution timestamp.
3. Hit each pad and zone one at a time, in a written order, and label the log.
4. Move the hi-hat pedal slowly open to closed and back; note CC numbers and value range.
5. Build the note-to-pad table from the log and compare it with the defaults above.

## What to capture per hit

- Timestamp (monotonic clock, millisecond or better).
- Note number, velocity (1 to 127), channel.
- Resolved pad, zone, and lane via a configurable mapping file.
- For the hi-hat: open/closed, and pedal position if used.

Ignore note-off messages unless they turn out to matter.

## Latency

- Measure the time from MIDI message arrival to the hit event being available to game logic.
- If possible, also estimate end-to-end latency from stick hit to on-screen reaction (for example with a high-frame-rate phone video of the pad and the screen). Describe the method and its limits.
- Report median, 95th percentile, and max over at least 100 hits.
- Note the OS, connection, and MIDI backend used.

## Constraints

- No stack chosen for the game. Spike code can use whatever reads USB MIDI easily and runs locally; keep it in `tools/` unless told otherwise.
- Free, local tools only.
- Don't change the kit's settings without noting what changed.

## Acceptance criteria

- Every pad and zone is detected and labeled correctly, including hi-hat open/closed and the pedal.
- Velocity is captured.
- Pad-to-lane mapping is configurable in a file, and changing it changes the output without code changes.
- Latency is measured and reported.
- Works on replay of a recorded capture, so it can be tested without the kit.

## How to verify

- Replay a labeled capture and check the parsed output against the labels.
- Change the mapping file and rerun.
- Show the latency numbers with the method.

## What to report

- Observed note map vs the Roland defaults.
- Hi-hat pedal behavior (CC number, range, timing relative to note-on).
- Latency numbers and method.
- Anything odd: double triggers, missed soft hits, rim vs head confusion, cross-stick.
- Artifacts: capture logs (without personal details), scripts, mapping file, exact commands.
