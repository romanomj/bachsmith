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


def build_chart_from_score(
    score_path: pathlib.Path,
    audio_path: pathlib.Path,
    output_chart_path: pathlib.Path | None = None,
    overlay_path: pathlib.Path | None = None,
    write_overlay: bool = True,
) -> tuple[dict[str, Any], dict[str, Any]]:
    score = json.loads(score_path.read_text(encoding="utf-8"))
    info = sf.info(str(audio_path))
    duration_s = round(float(info.duration), 4)
    if duration_s <= 0.0:
        raise ValueError(f"Audio file {audio_path} has non-positive duration ({duration_s}s)")

    audio_offset_s = float(score.get("audio_offset_s", 0.0))
    sections = score["sections"]
    tempo_map: list[dict[str, Any]] = []
    raw_notes: list[dict[str, Any]] = []
    prev_sec_start: float | None = None

    for sec in sections:
        start_s = float(sec["start_s"])
        if start_s < 0.0 or start_s > duration_s:
            raise ValueError(f"Section start_s {start_s}s out of bounds [0, {duration_s}]")
        if prev_sec_start is not None and start_s <= prev_sec_start:
            raise ValueError(
                f"Section start_s values must be strictly increasing ({prev_sec_start}s -> {start_s}s)"
            )
        prev_sec_start = start_s
        bpm = float(sec["bpm"])
        if bpm <= 0.0 or bpm > 400.0:
            raise ValueError(f"Section bpm {bpm} out of range (0, 400]")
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
                note_type = str(ev.get("note_type", "hit"))
                dur_val = ev.get("duration_s")
                if note_type == "roll":
                    if dur_val is None or float(dur_val) <= 0.0:
                        raise ValueError(
                            f"Roll note at measure {start_measure + m_idx} missing positive duration_s"
                        )
                    if t_s + float(dur_val) > duration_s + 0.5:
                        raise ValueError(
                            f"Roll note at {t_s}s + {dur_val}s exceeds song duration {duration_s}s"
                        )
                raw_notes.append({
                    "time_s": t_s,
                    "lane": lane,
                    "source_instrument": str(ev["source_instrument"]),
                    "note_type": note_type,
                    "articulation": ev.get("articulation"),
                    "duration_s": dur_val,
                    "velocity": ev.get("velocity"),
                    "confidence": ev.get("confidence", 0.98),
                })

    if not raw_notes:
        raise ValueError(f"Score {score_path} produced zero notes")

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

    audio_file_posix = audio_path.name
    if output_chart_path is not None:
        try:
            rel = audio_path.resolve().relative_to(output_chart_path.resolve().parent)
            audio_file_posix = rel.as_posix()
        except ValueError:
            audio_file_posix = audio_path.name

    chart = {
        "format_version": "1.0-draft",
        "song": {
            "title": str(score["title"]),
            "audio_file": audio_file_posix,
            "duration_s": duration_s,
            "chart_source": str(score.get("chart_source", "sheet")),
            "active_lanes": active_lanes,
        },
        "timing": {
            "audio_offset_s": audio_offset_s,
            "pre_roll_s": float(score.get("pre_roll_s", 1.5)),
            "tempo_map": tempo_map,
        },
        "notes": notes_out,
    }

    # Verify alignment against real audio onsets using effective note times (`time_s + audio_offset_s`)
    # via vectorized binary search (`np.searchsorted`).
    y, sr, t_frames, flux, peak_times = compute_onset_times(audio_path)
    unique_note_times = np.array(
        sorted({round(n["time_s"] + audio_offset_s, 4) for n in notes_out}),
        dtype=np.float64,
    )
    if len(peak_times) > 0 and len(unique_note_times) > 0:
        idx_hi = np.searchsorted(peak_times, unique_note_times)
        idx_right = np.clip(idx_hi, 0, len(peak_times) - 1)
        idx_left = np.clip(idx_hi - 1, 0, len(peak_times) - 1)
        err_right = np.abs(peak_times[idx_right] - unique_note_times)
        err_left = np.abs(peak_times[idx_left] - unique_note_times)
        errs_arr = np.minimum(err_left, err_right) * 1000.0
    else:
        errs_arr = np.array([0.0], dtype=np.float64)

    n_unique = max(1, len(unique_note_times))
    matched_50 = int(np.sum(errs_arr <= 50.0)) if len(peak_times) > 0 else 0
    matched_100 = int(np.sum(errs_arr <= 100.0)) if len(peak_times) > 0 else 0
    matched_300 = int(np.sum(errs_arr <= 300.0)) if len(peak_times) > 0 else 0

    report: dict[str, Any] = {
        "title": chart["song"]["title"],
        "duration_s": duration_s,
        "total_notes": len(notes_out),
        "unique_onset_times": int(len(unique_note_times)),
        "active_lanes": active_lanes,
        "audio_onset_match_50ms_pct": round(100.0 * matched_50 / n_unique, 1),
        "audio_onset_match_100ms_pct": round(100.0 * matched_100 / n_unique, 1),
        "audio_onset_match_300ms_pct": round(100.0 * matched_300 / n_unique, 1),
        "median_onset_err_ms": round(float(np.median(errs_arr)), 2),
        "p95_onset_err_ms": round(float(np.percentile(errs_arr, 95)), 2),
    }

    if write_overlay:
        target_overlay = overlay_path or (audio_path.parent / "work" / "overlay.png")
        target_overlay.parent.mkdir(parents=True, exist_ok=True)
        plot_overlay(
            y,
            sr,
            t_frames,
            flux,
            notes_out,
            audio_offset_s,
            target_overlay,
            chart["song"]["title"],
        )
        report["overlay_png"] = str(target_overlay)

    return chart, report


def plot_overlay(
    y: np.ndarray,
    sr: int,
    t_frames: np.ndarray,
    flux: np.ndarray,
    notes: list[dict[str, Any]],
    audio_offset_s: float,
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
    y_abs_max = float(np.max(np.abs(y_ds))) if len(y_ds) > 0 else 1.0
    y_lim = max(0.1, y_abs_max * 1.05)

    # Batch Matplotlib artists by lane (<= 8 draw calls instead of 2*N individual lines!)
    times_by_lane: dict[str, list[float]] = {}
    for n in notes:
        times_by_lane.setdefault(n["lane"], []).append(n["time_s"] + audio_offset_s)

    for lane, xs in sorted(times_by_lane.items()):
        col = lane_colors.get(lane, "#ffffff")
        ax1.vlines(xs, -y_lim, y_lim, colors=col, alpha=0.45, linewidth=0.8, label=lane)
        ax2.plot(xs, [0.2] * len(xs), linestyle="None", marker="|", color=col, markersize=10)

    ax1.set_ylim(-y_lim, y_lim)
    ax1.set_title(f"{title} — Waveform & Aligned Chart Notes ({len(notes)} notes)", color="#eef4ff", fontsize=13)
    ax1.set_ylabel("Amplitude", color="#d0d8f0")
    ax1.legend(loc="upper right", facecolor="#131a30", edgecolor="#334466", labelcolor="#eef4ff")

    ax2.plot(t_frames, np.maximum(0.0, flux), color="#55ddff", linewidth=0.7, alpha=0.85, label="Spectral Flux")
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
    parser.add_argument("--overlay", type=pathlib.Path, default=None, help="Custom output path for overlay PNG")
    parser.add_argument("--no-overlay", action="store_true", help="Skip generating the overlay PNG")
    args = parser.parse_args(argv)

    chart, report = build_chart_from_score(
        args.score_json,
        args.audio_wav,
        output_chart_path=args.output_chart_json,
        overlay_path=args.overlay,
        write_overlay=not args.no_overlay,
    )
    args.output_chart_json.parent.mkdir(parents=True, exist_ok=True)
    args.output_chart_json.write_text(json.dumps(chart, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
