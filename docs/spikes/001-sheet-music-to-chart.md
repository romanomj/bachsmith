# Spike 001: Sheet music to chart (M2)

Self-contained brief. Read [../../AGENTS.md](../../AGENTS.md) first.

## Goal

Find out whether a percussion part (sheet music) plus the practice recording can produce a chart that is accurate enough to play, and compare it with charting from audio alone.

This tests a **leading hypothesis, not a decision**: read the sheet music, unroll it into a straight timeline, and align it to the recording. The audio tells you *when*; the sheet music tells you *what*. The project owner decides the charting direction after seeing the results.

## Inputs

Provided locally by the maintainer, **not committed**:

- One percussion part as a scan or phone photo (PDF or image).
- The matching practice recording (MP3 or similar).

Put them under `songs/<piece>/`, which is gitignored. Don't put file names that identify a person in reports.

## Approach options to try

1. **Sheet music path (main hypothesis)**
   - Optical music recognition (OMR) on the scan, for example Audiveris or oemer, producing MusicXML.
   - If OMR output is poor, fix it in MuseScore and export MusicXML (cheap fallback). Record how long the fix took.
   - Parse MusicXML: notes, rests, percussion instrument per note, repeats, endings, codas.
   - Unroll repeats and codas into a linear sequence of beats.
   - Align to the recording with audio-to-score alignment (beat tracking, dynamic time warping, or similar), because a live band drifts in tempo.
   - Map written instruments to lanes (see open question on concert part to kit pads).
2. **Audio-only backup path**
   - Drum stem separation (for example Demucs) plus onset detection, with hits sorted by frequency band (kick, snare, hi-hat).
3. **Hybrid**, if it falls out naturally: use sheet music for what to hit and detected onsets for when.

Use free, local tools. No paid APIs or services.

## Constraints

- Offline processing only.
- No stack chosen for the game; spike scripts can use whatever is quickest and runs locally. Keep them in `tools/`. Don't add game code to `src/`.
- Concert band audio: percussion is often buried under the winds, and stem separators are trained mostly on pop and rock. Expect the audio-only path to struggle.
- OMR is known to be weaker on percussion notation than on pitched parts.

## Acceptance criteria

- A chart file in the draft format ([../chart-format.md](../chart-format.md)) for the sheet music path.
- A **hand-checked reference**: note times and instruments for the piece (or a representative section of at least 1 minute), produced by listening and tapping or marking onsets by hand. Describe how it was made.
- A timing accuracy report for each path run:
  - Percentage of reference notes matched within ±50 ms and within ±100 ms (a match also requires the right instrument or lane).
  - Missed notes and extra notes, as counts and percentages.
  - Median and 95th percentile timing error of matched notes.
  - Where it breaks: repeats, tempo changes, rests, dense passages.
- Manual effort recorded: minutes spent fixing OMR output or the chart.

## How to verify

- Run the pipeline from the raw inputs with a single documented command and get the chart and report.
- Plot or overlay chart note times on the audio waveform or onset curve, and include an image.
- Spot-check at least 10 matched notes by ear.

## What to report

- Which approach options ran, with tool versions.
- The accuracy numbers above, per path.
- Manual effort per path.
- Failure modes and whether they're fixable by the chart fix step.
- A recommendation, clearly labeled as a recommendation. The decision belongs to the project owner.
- Artifacts: chart file(s), report, overlay image(s), scripts, and exact commands.
