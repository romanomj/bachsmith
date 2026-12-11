# Open questions

## New since 2026-12-10

- [x] **Percussion sheet music:** answered 2026-12-10. The percussion sheet music is sent separately from the audio.
- [ ] **Charting direction (hypothesis, pending spike 001):** leading idea is sheet music + audio: optical music recognition (e.g. Audiveris, oemer) of the percussion part to MusicXML, unroll repeats/codas into a linear timeline, then align to the recording (beat tracking / DTW) since live band tempo drifts. Manual fix in MuseScore as cheap fallback. Audio-only drum detection stays the backup path. Risk: OMR is weaker on percussion notation. Not a decision until [spike 001](spikes/001-sheet-music-to-chart.md) reports.
- [ ] **Lane count vs. ~8 kit inputs:** suggestion (not decided): give the kick a special move (for example a ground shockwave) and keep about 5 or 6 blaster columns.
- [ ] **Concert part to kit pads:** the drummer's percussion part may map concert instruments (bass drum, crash cymbals, etc.) onto kit pads. How should concert parts map to kit pads and lanes?
- [ ] **Chart correction:** how does a chart get fixed when auto-charting gets a concert band recording wrong? Manual editor, second note source, or both?

## Earlier

- Platform: desktop app, web, or something else?
- Stack and language?
- Which audio file formats (mp3, wav, others) are supported?
- Chart generation approach, and what's the quality bar?
- Latency and calibration for MIDI and audio input?
- Scoring windows: how wide, and how strict?
- Offline vs cloud processing, and what does cloud cost?
- How do the players pick songs (UI)?

## Public repo (2026-12-10)

- [x] **License:** MIT (decided 2026-12-10, see decisions.md).
