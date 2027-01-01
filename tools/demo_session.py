#!/usr/bin/env python3
"""Generate a two-track multitrack demo session with 16-bit PCM WAV clips."""

import argparse
import json
import math
import struct
import wave
from pathlib import Path

DEFAULT_OUTPUT = "/tmp/opencode/sg-demo-session"
SAMPLE_RATE = 44100
CLIP_SECONDS = 2
AMPLITUDE = 0.3
FADE_SECONDS = 0.02

MASTER_FX = {
    "compressor": {
        "enabled": False,
        "threshold_db": -18.0,
        "ratio": 3.0,
        "attack_ms": 5.0,
        "release_ms": 120.0,
    },
    "delay": {
        "enabled": False,
        "time_ms": 250.0,
        "feedback": 0.35,
        "mix": 0.2,
    },
    "reverb": {
        "enabled": False,
        "room_size": 0.5,
        "damping": 0.5,
        "mix": 0.2,
    },
    "limiter_enabled": False,
    "channel_gain_db": 0.0,
    "pan": 0.0,
}


def write_tone(path: Path, frequency_hz: float) -> None:
    frames = SAMPLE_RATE * CLIP_SECONDS
    fade = int(SAMPLE_RATE * FADE_SECONDS)
    pcm = bytearray()
    for index in range(frames):
        envelope = max(0.0, min(1.0, index / fade, (frames - 1 - index) / fade))
        sample = int(round(
            32767.0 * AMPLITUDE * envelope
            * math.sin(2.0 * math.pi * frequency_hz * index / SAMPLE_RATE)
        ))
        pcm.extend(struct.pack("<hh", sample, sample))
    with wave.open(str(path), "wb") as wav:
        wav.setnchannels(2)
        wav.setsampwidth(2)
        wav.setframerate(SAMPLE_RATE)
        wav.writeframes(bytes(pcm))


def build_session(output: Path) -> dict:
    tone_a = (output / "tone_a.wav").resolve()
    tone_b = (output / "tone_b.wav").resolve()
    return {
        "format": "soundgiraffe-multitrack",
        "version": 1,
        "name": "Multitrack Demo",
        "sample_rate": SAMPLE_RATE,
        "tempo_bpm": 120.0,
        "time_signature": [4, 4],
        "loop_start_ms": 0,
        "loop_end_ms": 2500,
        "tracks": [
            {
                "id": "t1",
                "name": "Low Tone (220 Hz)",
                "color": "#4f8ef7",
                "muted": False,
                "solo": False,
                "gain_db": 0.0,
                "pan": -0.25,
                "clips": [
                    {
                        "path": str(tone_a),
                        "offset_ms": 0,
                        "start_ms": 0,
                        "end_ms": None,
                        "gain_db": 0.0,
                    }
                ],
            },
            {
                "id": "t2",
                "name": "High Tone (330 Hz)",
                "color": "#ff8800",
                "muted": False,
                "solo": False,
                "gain_db": -3.0,
                "pan": 0.25,
                "clips": [
                    {
                        "path": str(tone_b),
                        "offset_ms": 500,
                        "start_ms": 0,
                        "end_ms": None,
                        "gain_db": 0.0,
                    }
                ],
            },
        ],
        "master_fx": MASTER_FX,
    }


def generate(output: Path) -> list[Path]:
    output.mkdir(parents=True, exist_ok=True)
    tone_a = output / "tone_a.wav"
    tone_b = output / "tone_b.wav"
    write_tone(tone_a, 220.0)
    write_tone(tone_b, 330.0)
    session_path = output / "demo.sgsession"
    session_path.write_text(
        json.dumps(build_session(output), indent=2) + "\n", encoding="utf-8"
    )
    return [tone_a, tone_b, session_path]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", nargs="?", default=DEFAULT_OUTPUT,
                        help=f"output directory (default: {DEFAULT_OUTPUT})")
    args = parser.parse_args()
    files = generate(Path(args.output))
    print(f"Generated {len(files)} files in {args.output}:")
    for path in files:
        print(f"  {path.name}")


if __name__ == "__main__":
    main()
