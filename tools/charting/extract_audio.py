"""Extract audio tracks from video/container files (e.g. .mov, .mp4) into WAV.

Generic offline helper for Bachsmith song prep (`tools/charting/`).
Uses `imageio-ffmpeg`'s bundled ffmpeg binary so no system ffmpeg install is needed.
"""

from __future__ import annotations

import argparse
import pathlib
import subprocess
import sys

import imageio_ffmpeg
import soundfile as sf


def extract_audio(src: pathlib.Path, dst: pathlib.Path, sample_rate: int = 44100) -> dict:
    if not src.exists():
        raise FileNotFoundError(f"Input file not found: {src}")
    dst.parent.mkdir(parents=True, exist_ok=True)
    ffmpeg = imageio_ffmpeg.get_ffmpeg_exe()
    cmd = [
        ffmpeg,
        "-y",
        "-i",
        str(src),
        "-vn",
        "-acodec",
        "pcm_s16le",
        "-ar",
        str(sample_rate),
        "-ac",
        "2",
        str(dst),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed ({res.returncode}):\n{res.stderr}")
    info = sf.info(str(dst))
    return {
        "output": str(dst),
        "sample_rate": info.samplerate,
        "channels": info.channels,
        "duration_s": round(info.duration, 4),
        "frames": info.frames,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Extract stereo WAV audio from a .mov/.mp4 file.")
    parser.add_argument("input", type=pathlib.Path, help="Source audio/video file (e.g. .mov)")
    parser.add_argument("output", type=pathlib.Path, help="Destination .wav path (e.g. songs/<piece>/audio.wav)")
    parser.add_argument("--sr", type=int, default=44100, help="Output sample rate in Hz (default: 44100)")
    args = parser.parse_args(argv)
    meta = extract_audio(args.input, args.output, sample_rate=args.sr)
    print(f"OK: {meta['output']} ({meta['duration_s']:.3f}s, {meta['sample_rate']} Hz, {meta['channels']}ch)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
