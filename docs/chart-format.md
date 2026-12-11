# Chart format (DRAFT)

Status: **DRAFT.** Every field below is a placeholder, to be finalized in milestone M3 ([roadmap.md](roadmap.md)). The spikes (M1, M2) may add or rename fields; record the result in [decisions.md](decisions.md) when M3 is settled.

The chart is the contract between the charting pipeline (`tools/`) and the game (`src/`).

## Proposed shape (DRAFT)

```json
{
  "format_version": "0.1-draft",
  "song": {
    "title": "Example",
    "audio_file": "song.wav",
    "duration_s": 180.0,
    "chart_source": "sheet | audio | manual | mixed"
  },
  "timing": {
    "audio_offset_s": 0.0,
    "tempo_map": []
  },
  "notes": [
    {
      "time_s": 12.345,
      "lane": "snare",
      "source_instrument": "snare drum",
      "velocity": null,
      "confidence": null
    }
  ]
}
```

## Fields (DRAFT)

| Field | Meaning |
| --- | --- |
| `format_version` | Chart format version, for future migrations. |
| `song.title` | Display title. |
| `song.audio_file` | Audio file the chart plays against, relative to the song folder. |
| `song.duration_s` | Length of the audio. |
| `song.chart_source` | How the chart was made: sheet music, audio-only, manual, or mixed. |
| `timing.audio_offset_s` | Shift applied to all note times to line the chart up with the audio. |
| `timing.tempo_map` | Optional beat or tempo points, useful for editing and alignment. |
| `notes[].time_s` | Note time in seconds from the start of the audio. |
| `notes[].lane` | Game lane / blaster column. Pad-to-lane mapping is configurable and may live outside the chart. |
| `notes[].source_instrument` | Instrument as written in the source (for example bass drum, snare, crash cymbals). Concert parts may map to kit pads differently. |
| `notes[].velocity` | Optional loudness, if known. |
| `notes[].confidence` | Optional charting confidence, useful for the chart fix step. |

## Open points for M3

- JSON vs another format.
- Whether lanes are stored in the chart or derived from `source_instrument` plus the mapping config.
- How simultaneous notes (for example kick plus crash) are represented.
- Whether edits from the chart fix step are stored in the chart or as a separate overlay.
