"""Generic offline score-to-audio aligner, verifier, and overlay plotter for Bachsmith.

Reads a piecewise section-aligned score JSON (e.g. `songs/<piece>/work/score.json`)
and a backing audio file (`songs/<piece>/audio.wav`), emits a strictly valid
Bachsmith `1.0-draft` `chart.json`, checks every note against detected audio onsets,
and renders a waveform + onset + chart-note overlay PNG.
"""

from __future__ import annotations

import argparse
import json
import pathlib
from typing import Any

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
import soundfile as sf
from scipy import signal

CANONICAL_LANES = ("crash", "hihat", "kick", "ride", "snare", "tom1", "tom2", "tom3")


def compute_onset_times(wav_path: pathlib.Path) -> tuple[np.ndarray, int, np.ndarray, np.ndarray, np.ndarray]:
    data, sr = sf.read(str(wav_path), dtype="float32")
    y = data.mean(axis=1) if data.ndim > 1 else data
    n_fft = 2048
    hop = 256
    f, t_frames, Z = signal.stft(y, fs=sr, nperseg=n_fft, noverlap=n_fft - hop)
    mag = np.log1p(100.0 * np.abs(Z))
    flux = np.maximum(0.0, np.diff(mag, axis=1, prepend=mag[:, :1])).mean(axis=0)
    flux = (flux - np.median(flux)) / (np.std(flux) + 1e-9)
    min_dist = int(0.09 * sr / hop)
    peaks, _ = signal.find_peaks(flux, height=0.6, distance=min_dist, prominence=0.4)
    return y, sr, t_frames, flux, t_frames[peaks]


def build_chart_from_score(score_path: pathlib.Path, audio_path: pathlib.Path) -> tuple[dict[str, Any], dict[str, Any]]:
    score = json.loads(score_path.read_text(encoding="utf-8"))
    info = sf.info(str(audio_path))
    duration_s = round(float(info.duration), 4)

    sections = score["sections"]
    tempo_map: list[dict[str, Any]] = []
    raw_notes: list[dict[str, Any]] = []

    for sec in sections:
        start_s = float(sec["start_s"])
        bpm = float(sec["bpm"])
        beats_per_bar = int(sec.get("beats_per_bar", 4))
        time_sig = str(sec.get("time_signature", f"{beats_per_bar}/4"))
        beat_s = 60.0 / bpm
        tempo_map.append({
            "time_s": round(start_s, 4),
            "bpm": round(bpm, 3),
            "time_signature": time_sig,
        })
        start_measure = int(sec["start_measure"])
        for m_idx, bar in enumerate(sec["measures"]):
            bar_start_s = start_s + m_idx * beats_per_bar * beat_s
            for ev in bar:
                beat_offset = float(ev["beat"])
                lane = str(ev["lane"])
                if lane not in CANONICAL_LANES:
                    raise ValueError(f"Non-canonical lane {lane!r} in measure {start_measure + m_idx}")
                t_s = round(bar_start_s + beat_offset * beat_s, 4)
                if t_s < 0.0 or t_s > duration_s:
                    raise ValueError(f"Note time {t_s}s out of bounds [0, {duration_s}] at measure {start_measure + m_idx}")
                raw_notes.append({
                    "time_s": t_s,
                    "lane": lane,
                    "source_instrument": str(ev["source_instrument"]),
                    "note_type": str(ev.get("note_type", "hit")),
                    "articulation": ev.get("articulation"),
                    "duration_s": ev.get("duration_s"),
                    "velocity": ev.get("velocity"),
                    "confidence": ev.get("confidence", 0.98),
                })

    # Deduplicate exact (time_s, lane) if any, keeping higher velocity
    dedup: dict[tuple[float, str], dict[str, Any]] = {}
    for n in raw_notes:
        key = (n["time_s"], n["lane"])
        if key not in dedup:
            dedup[key] = n
        else:
            prev_v = dedup[key].get("velocity") or 0.0
            cur_v = n.get("velocity") or 0.0
            if cur_v > prev_v:
                dedup[key] = n

    sorted_notes = sorted(dedup.values(), key=lambda x: (x["time_s"], x["lane"]))
    notes_out: list[dict[str, Any]] = []
    for idx, n in enumerate(sorted_notes, start=1):
        entry: dict[str, Any] = {
            "id": f"n{idx:04d}",
            "time_s": n["time_s"],
            "lane": n["lane"],
            "source_instrument": n["source_instrument"],
            "note_type": n["note_type"],
        }
        if n.get("articulation") is not None:
            entry["articulation"] = n["articulation"]
        if n["note_type"] == "roll":
            entry["duration_s"] = round(float(n["duration_s"]), 4)
        if n.get("velocity") is not None:
            entry["velocity"] = round(float(n["velocity"]), 3)
        if n.get("confidence") is not None:
            entry["confidence"] = round(float(n["confidence"]), 3)
        notes_out.append(entry)

    active_lanes = sorted({n["lane"] for n in notes_out})

    chart = {
        "format_version": "1.0-draft",
        "song": {
            "title": str(score["title"]),
            "audio_file": audio_path.name,
            "duration_s": duration_s,
            "chart_source": str(score.get("chart_source", "sheet")),
            "active_lanes": active_lanes,
        },
        "timing": {
            "audio_offset_s": float(score.get("audio_offset_s", 0.0)),
            "pre_roll_s": float(score.get("pre_roll_s", 1.5)),
            "tempo_map": tempo_map,
        },
        "notes": notes_out,
    }

    # Verify alignment against real audio onsets (unique note timestamps)
    y, sr, t_frames, flux, peak_times = compute_onset_times(audio_path)
    unique_note_times = sorted({n["time_s"] for n in notes_out})
    errs_ms = []
    matched_50 = 0
    matched_100 = 0
    matched_300 = 0
    for nt in unique_note_times:
        if len(peak_times) == 0:
            continue
        nearest_idx = int(np.argmin(np.abs(peak_times - nt)))
        err = abs(float(peak_times[nearest_idx] - nt)) * 1000.0
        errs_ms.append(err)
        if err <= 50.0:
            matched_50 += 1
        if err <= 100.0:
            matched_100 += 1
        if err <= 300.0:
            matched_300 += 1

    errs_arr = np.array(errs_ms, dtype=np.float64) if errs_ms else np.array([0.0])
    report = {
        "title": chart["song"]["title"],
        "duration_s": duration_s,
        "total_notes": len(notes_out),
        "unique_onset_times": len(unique_note_times),
        "active_lanes": active_lanes,
        "audio_onset_match_50ms_pct": round(100.0 * matched_50 / max(1, len(unique_note_times)), 1),
        "audio_onset_match_100ms_pct": round(100.0 * matched_100 / max(1, len(unique_note_times)), 1),
        "audio_onset_match_300ms_pct": round(100.0 * matched_300 / max(1, len(unique_note_times)), 1),
        "median_onset_err_ms": round(float(np.median(errs_arr)), 2),
        "p95_onset_err_ms": round(float(np.percentile(errs_arr, 95)), 2),
    }

    # Render 2-panel overlay PNG in work/
    work_dir = audio_path.parent / "work"
    work_dir.mkdir(parents=True, exist_ok=True)
    overlay_path = work_dir / "overlay.png"
    plot_overlay(y, sr, t_frames, flux, notes_out, overlay_path, chart["song"]["title"])
    report["overlay_png"] = str(overlay_path)

    return chart, report


def plot_overlay(
    y: np.ndarray,
    sr: int,
    t_frames: np.ndarray,
    flux: np.ndarray,
    notes: list[dict[str, Any]],
    out_path: pathlib.Path,
    title: str,
) -> None:
    dur = len(y) / sr
    # Downsample waveform for fast crisp plot
    step = max(1, len(y) // 8000)
    t_wav = np.arange(0, len(y), step) / sr
    y_ds = y[::step]

    lane_colors = {
        "kick": "#ff9922",
        "snare": "#22e5ff",
        "hihat": "#ccff33",
        "tom1": "#ff6666",
        "tom2": "#33ff99",
        "tom3": "#44aaff",
        "crash": "#ff33cc",
        "ride": "#8888ff",
    }

    fig, (ax1, ax2) = plt.subplots(2, 1, figsize=(16, 7), sharex=True, gridspec_kw={"height_ratios": [2, 1]})
    fig.patch.set_facecolor("#0b0f1e")
    for ax in (ax1, ax2):
        ax.set_facecolor("#0b0f1e")
        ax.tick_params(colors="#d0d8f0")
        for sp in ax.spines.values():
            sp.set_color("#334466")

    ax1.plot(t_wav, y_ds, color="#4c6b9a", linewidth=0.5, alpha=0.8)
    seen = set()
    for n in notes:
        lane = n["lane"]
        lbl = lane if lane not in seen else None
        seen.add(lane)
        ax1.axvline(n["time_s"], color=lane_colors.get(lane, "#ffffff"), alpha=0.45, linewidth=0.8, label=lbl)
    ax1.set_title(f"{title} — Waveform & Aligned Chart Notes ({len(notes)} notes)", color="#eef4ff", fontsize=13)
    ax1.set_ylabel("Amplitude", color="#d0d8f0")
    ax1.legend(loc="upper right", facecolor="#131a30", edgecolor="#334466", labelcolor="#eef4ff")

    ax2.plot(t_frames, np.maximum(0.0, flux), color="#55ddff", linewidth=0.7, alpha=0.85, label="Spectral Flux")
    for n in notes:
        ax2.plot(n["time_s"], 0.2, marker="|", color=lane_colors.get(n["lane"], "#ffffff"), markersize=10)
    ax2.set_xlabel("Time (seconds)", color="#d0d8f0")
    ax2.set_ylabel("Onset Flux", color="#d0d8f0")
    ax2.set_xlim(0.0, dur)

    plt.tight_layout()
    fig.savefig(str(out_path), dpi=130, facecolor=fig.get_facecolor())
    plt.close(fig)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build & verify a Bachsmith 1.0-draft chart from a score JSON + audio.")
    parser.add_argument("score_json", type=pathlib.Path)
    parser.add_argument("audio_wav", type=pathlib.Path)
    parser.add_argument("output_chart_json", type=pathlib.Path)
    args = parser.parse_args(argv)

    chart, report = build_chart_from_score(args.score_json, args.audio_wav)
    args.output_chart_json.parent.mkdir(parents=True, exist_ok=True)
    args.output_chart_json.write_text(json.dumps(chart, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
