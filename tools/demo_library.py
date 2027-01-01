#!/usr/bin/env python3
"""Generate a small synthetic music library for trying out SoundGiraffe."""

import argparse
import io
import struct
import wave
from pathlib import Path

DEFAULT_OUTPUT = "/tmp/opencode/sg-demo-music"
SAMPLE_RATE = 8000

TRACKS = [
    ("Aurora Field", 1, "Neon Sunrise", "Night Drive", "Electronic", 2021, 5, 1,
     ["Neon sunrise over empty streets", "The city hums a quiet tune"]),
    ("Aurora Field", 2, "Glass Horizon", "Night Drive", "Electronic", 2021, 4, 2,
     ["Glass horizon, pale and blue", "Every signal fades to you"]),
    ("Boreal Choir", 1, "Ice and Pine", "Northern Light", "Ambient", 2019, 3, 2,
     ["Snow on branches, soft and deep", "Winter holds the trees asleep"]),
    ("Boreal Choir", 2, "Still Water", "Northern Light", "Ambient", 2019, 5, 1,
     ["Still water under grey sky", "Let the quiet drift on by"]),
    ("Copper Kite", 1, "Paper Boat", "Small Hours", "Folk", 2023, 2, 1,
     ["Fold a boat from yesterday", "Send it down the rainy lane"]),
    ("Copper Kite", 2, "Sunday Window", "Small Hours", "Folk", 2023, 4, 2,
     ["Sunlight on the window frame", "Nothing here needs a name"]),
]


def syncsafe(value: int) -> bytes:
    return bytes([
        (value >> 21) & 0x7F,
        (value >> 14) & 0x7F,
        (value >> 7) & 0x7F,
        value & 0x7F,
    ])


def id3_frame(frame_id: str, payload: bytes) -> bytes:
    return frame_id.encode("ascii") + struct.pack(">I", len(payload)) + b"\0\0" + payload


def text_frame(frame_id: str, text: str) -> bytes:
    return id3_frame(frame_id, b"\0" + text.encode("latin-1"))


def popm_frame(rating: int) -> bytes:
    # Stars 0..5 mapped onto the POPM 0..255 scale used by the ID3 parser.
    byte = [0, 51, 102, 128, 196, 255][max(0, min(5, rating))]
    return id3_frame("POPM", b"soundgiraffe\0" + bytes([byte]) + struct.pack(">I", 0))


def id3v23_tag(frames: list[bytes]) -> bytes:
    body = b"".join(frames)
    return b"ID3\x03\x00\x00" + syncsafe(len(body)) + body


def wav_bytes(seconds: int) -> bytes:
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as wav:
        wav.setnchannels(1)
        wav.setsampwidth(2)
        wav.setframerate(SAMPLE_RATE)
        wav.writeframes(b"\0\0" * (SAMPLE_RATE * seconds))
    return buffer.getvalue()


def wav_with_id3_chunk(wav: bytes, tag: bytes) -> bytes:
    """Embed an ID3v2 tag in a standard RIFF `id3 ` chunk (lofty-compatible)."""
    riff_size = struct.unpack_from("<I", wav, 4)[0]
    # RIFF size covers everything after the first 8 bytes.
    end = 8 + riff_size
    fmt_end = 12 + 8 + struct.unpack_from("<I", wav, 16)[0]
    fmt_end += fmt_end % 2
    chunk = b"id3 " + struct.pack("<I", len(tag)) + tag + (b"\0" if len(tag) % 2 else b"")
    out = bytearray(wav[:fmt_end] + chunk + wav[fmt_end:end])
    struct.pack_into("<I", out, 4, len(out) - 8)
    return bytes(out)


def lrc_text(seconds: int, lines: list[str]) -> str:
    step = seconds / (len(lines) + 1)
    return "".join(f"[00:{step * (i + 1):05.2f}]{line}\n" for i, line in enumerate(lines))


def generate(output: Path) -> list[Path]:
    output.mkdir(parents=True, exist_ok=True)
    created: list[Path] = []
    playlist = ["#EXTM3U"]

    for artist, number, title, album, genre, year, rating, seconds, lines in TRACKS:
        stem = f"{artist} - {number:02d} - {title}"
        tag = id3v23_tag([
            text_frame("TIT2", title),
            text_frame("TPE1", artist),
            text_frame("TALB", album),
            text_frame("TCON", genre),
            text_frame("TYER", str(year)),
            text_frame("TRCK", f"{number}/{len(TRACKS)}"),
            popm_frame(rating),
        ])
        wav_path = output / f"{stem}.wav"
        wav_path.write_bytes(wav_with_id3_chunk(wav_bytes(seconds), tag))
        created.append(wav_path)

        lrc_path = output / f"{stem}.lrc"
        lrc_path.write_text(lrc_text(seconds, lines), encoding="utf-8")
        created.append(lrc_path)

        playlist.append(f"#EXTINF:{seconds},{artist} - {title}")
        playlist.append(f"{wav_path.name}")

    m3u_path = output / "demo.m3u"
    m3u_path.write_text("\n".join(playlist) + "\n", encoding="utf-8")
    created.append(m3u_path)
    return created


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
