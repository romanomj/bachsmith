"""Extract audio tracks from video/container files (e.g. .mov, .mp4) into WAV/FLAC/OGG/MP3.

Generic offline helper for Bachsmith song prep (`tools/charting/`).
Uses `imageio-ffmpeg`'s bundled ffmpeg binary so no system ffmpeg install is needed.
"""

from __future__ import annotations

import argparse
import math
import os
import pathlib
import subprocess

import imageio_ffmpeg
import numpy as np
import soundfile as sf

CODEC_BY_EXT: dict[str, list[str]] = {
    ".wav": ["-acodec", "pcm_s16le"],
    ".flac": ["-acodec", "flac"],
    ".ogg": ["-acodec", "libvorbis", "-q:a", "6"],
    ".mp3": ["-acodec", "libmp3lame", "-q:a", "2"],
}


def extract_audio(
    src: pathlib.Path,
    dst: pathlib.Path,
    sample_rate: int = 44100,
    normalize: bool = False,
) -> dict:
    if not src.exists():
        raise FileNotFoundError(f"Input file not found: {src}")
    ext = dst.suffix.lower()
    if ext not in CODEC_BY_EXT:
        supported = ", ".join(sorted(CODEC_BY_EXT))
        raise ValueError(f"Unsupported output extension {ext!r} (supported: {supported})")

    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp_dst = dst.with_name(f"{dst.stem}.tmp{ext}")
    ffmpeg = imageio_ffmpeg.get_ffmpeg_exe()
    cmd = [
        ffmpeg,
        "-y",
        "-i",
        str(src),
        "-vn",
    ]
    if normalize:
        cmd.extend(["-af", "loudnorm=I=-14:TP=-1.0:LRA=11"])
    cmd.extend(CODEC_BY_EXT[ext])
    cmd.extend([
        "-ar",
        str(sample_rate),
        "-ac",
        "2",
        str(tmp_dst),
    ])

    try:
        res = subprocess.run(cmd, capture_output=True, text=True)
        if res.returncode != 0:
            raise RuntimeError(f"ffmpeg failed ({res.returncode}):\n{res.stderr}")
        os.replace(tmp_dst, dst)
    except Exception:
        if tmp_dst.exists():
            tmp_dst.unlink(missing_ok=True)
        raise

    info = sf.info(str(dst))
    data, _ = sf.read(str(dst), dtype="float32")
    peak = float(np.max(np.abs(data))) if data.size > 0 else 0.0
    rms = float(np.sqrt(np.mean(data * data))) if data.size > 0 else 0.0
    peak_dbfs = round(20.0 * math.log10(peak), 2) if peak > 1e-12 else -120.0
    rms_dbfs = round(20.0 * math.log10(rms), 2) if rms > 1e-12 else -120.0

    return {
        "output": str(dst),
        "sample_rate": info.samplerate,
        "channels": info.channels,
        "duration_s": round(info.duration, 4),
        "frames": info.frames,
        "peak_dbfs": peak_dbfs,
        "rms_dbfs": rms_dbfs,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Extract stereo audio (WAV/FLAC/OGG/MP3) from a .mov/.mp4 file atomically."
    )
    parser.add_argument("input", type=pathlib.Path, help="Source audio/video file (e.g. .mov)")
    parser.add_argument("output", type=pathlib.Path, help="Destination audio path (e.g. songs/<piece>/audio.wav)")
    parser.add_argument("--sr", type=int, default=44100, help="Output sample rate in Hz (default: 44100)")
    parser.add_argument(
        "--normalize",
        action="store_true",
        help="Apply EBU R128 loudness normalization (-14 LUFS, -1 dBTP) via ffmpeg loudnorm",
    )
    args = parser.parse_args(argv)
    meta = extract_audio(args.input, args.output, sample_rate=args.sr, normalize=args.normalize)
    print(
        f"OK: {meta['output']} ({meta['duration_s']:.3f}s, {meta['sample_rate']} Hz, "
        f"{meta['channels']}ch, peak={meta['peak_dbfs']:.1f} dBFS, rms={meta['rms_dbfs']:.1f} dBFS)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
