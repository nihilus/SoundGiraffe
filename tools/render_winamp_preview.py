#!/usr/bin/env python3
"""Render the 1990s Winamp 2.x preview screenshot with Pillow."""

from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "docs/screenshots/desktop-winamp-classic.png"
ICON = ROOT / "docs/icon.png"
DEMO = Path("/tmp/opencode/sg-demo-music")

W, H = 1100, 980
SS = 3
SCALE = 1.75
U = SCALE * SS
CLASSIC_WIDTH = 275.0

FONT_MONO = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"
FONT_SANS = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
FONT_BOLD = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"

CHROME = (0x2E, 0x35, 0x40)
PANEL = (0x20, 0x27, 0x32)
RAISED = (0x3A, 0x43, 0x50)
BEVEL_LIGHT = (0x62, 0x6F, 0x80)
BEVEL_DARK = (0x0C, 0x10, 0x16)
TITLEBAR = (0x1B, 0x2E, 0x52)
TITLEBAR_TEXT = (0xE8, 0xF0, 0xFF)
LCD_BG = (0x00, 0x0C, 0x00)
LCD_FG = (0x00, 0xFF, 0x00)
LCD_DIM = (0x0A, 0x1F, 0x0B)
TEXT = (0xE6, 0xED, 0xF5)
TASKBAR = (0xC0, 0xC0, 0xC0)

SEGMENTS = (
    (1, 1, 1, 1, 1, 1, 0),
    (0, 1, 1, 0, 0, 0, 0),
    (1, 1, 0, 1, 1, 0, 1),
    (1, 1, 1, 1, 0, 0, 1),
    (0, 1, 1, 0, 0, 1, 1),
    (1, 0, 1, 1, 0, 1, 1),
    (1, 0, 1, 1, 1, 1, 1),
    (1, 1, 1, 0, 0, 0, 0),
    (1, 1, 1, 1, 1, 1, 1),
    (1, 1, 1, 1, 0, 1, 1),
)

EQ_LABELS = ("60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K")
EQ_GAINS = (0.68, 0.62, 0.55, 0.48, 0.54, 0.62, 0.70, 0.76, 0.82, 0.86)
SPECTRUM_LEVELS = (
    0.72, 0.86, 0.66, 0.58, 0.78, 0.94, 0.72, 0.54,
    0.64, 0.84, 0.76, 0.48, 0.60, 0.90, 0.68, 0.52,
    0.44, 0.62, 0.50, 0.38, 0.42, 0.30, 0.26, 0.20,
)

_FONTS: dict[tuple[str, float], ImageFont.FreeTypeFont] = {}


def p(v: float) -> int:
    """Winamp logical px -> supersampled device px."""
    return int(round(v * U))


def c(v: float) -> int:
    """Final canvas px -> supersampled device px."""
    return p(v / SCALE)


def font(path: str, size: float) -> ImageFont.FreeTypeFont:
    key = (path, size)
    if key not in _FONTS:
        _FONTS[key] = ImageFont.truetype(path, max(1, p(size)))
    return _FONTS[key]


def _bevel(
    draw: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
    raised: bool,
    light: tuple[int, int, int],
    dark: tuple[int, int, int],
    width: int,
) -> None:
    x0, y0, x1, y1 = box
    hi, lo = (light, dark) if raised else (dark, light)
    draw.line([(x0, y0), (x1, y0)], fill=hi, width=width)
    draw.line([(x0, y0), (x0, y1)], fill=hi, width=width)
    draw.line([(x1, y0), (x1, y1)], fill=lo, width=width)
    draw.line([(x0, y1), (x1, y1)], fill=lo, width=width)


def draw_bevel(
    draw: ImageDraw.ImageDraw,
    box: tuple[float, float, float, float],
    raised: bool = True,
    light: tuple[int, int, int] = BEVEL_LIGHT,
    dark: tuple[int, int, int] = BEVEL_DARK,
    width: float = 0.6,
) -> None:
    x0, y0, x1, y1 = box
    _bevel(draw, (p(x0), p(y0), p(x1), p(y1)), raised, light, dark, max(1, p(width)))


def canvas_bevel(
    draw: ImageDraw.ImageDraw,
    box: tuple[float, float, float, float],
    raised: bool = True,
    width: float = 1.0,
) -> None:
    x0, y0, x1, y1 = box
    _bevel(draw, (c(x0), c(y0), c(x1), c(y1)), raised, BEVEL_LIGHT, BEVEL_DARK, max(1, c(width)))


class Window:
    """Paint a 275px Winamp 2.x window in logical coordinates."""

    def __init__(self, draw: ImageDraw.ImageDraw, x: float, y: float) -> None:
        self.draw = draw
        self.ox = x / SCALE
        self.oy = y / SCALE

    def pt(self, x: float, y: float) -> tuple[int, int]:
        return (p(self.ox + x), p(self.oy + y))

    def box(self, x: float, y: float, w: float, h: float) -> tuple[float, float, float, float]:
        return (self.ox + x, self.oy + y, self.ox + x + w, self.oy + y + h)

    def rect(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        fill: tuple[int, int, int] | None = None,
        bevel: bool = False,
        raised: bool = True,
    ) -> None:
        b = self.box(x, y, w, h)
        if fill is not None:
            self.draw.rectangle([p(b[0]), p(b[1]), p(b[2]), p(b[3])], fill=fill)
        if bevel:
            draw_bevel(self.draw, b, raised)

    def poly(self, points: list[tuple[float, float]], fill: tuple[int, int, int]) -> None:
        self.draw.polygon([self.pt(x, y) for x, y in points], fill=fill)

    def line(
        self,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        fill: tuple[int, int, int],
        width: float = 1.0,
    ) -> None:
        self.draw.line([self.pt(x0, y0), self.pt(x1, y1)], fill=fill, width=max(1, p(width)))

    def text(
        self,
        x: float,
        y: float,
        text: str,
        size: float,
        fill: tuple[int, int, int],
        mono: bool = False,
        bold: bool = False,
        anchor: str = "lm",
    ) -> None:
        face = FONT_MONO if mono else (FONT_BOLD if bold else FONT_SANS)
        self.draw.text(self.pt(x, y), text, font=font(face, size), fill=fill, anchor=anchor)

    def frame(self, title: str, height: float) -> None:
        self.rect(0, 0, CLASSIC_WIDTH, height, fill=CHROME, bevel=True, raised=True)
        self.rect(3, 2, 269, 15, fill=TITLEBAR, bevel=True, raised=True)
        self.line(4.0, 3.0, 270.0, 3.0, RAISED)
        self.text(7, 9.5, title, 9.0, TITLEBAR_TEXT, mono=True)
        for i, glyph in enumerate(("_", "\u2630", "\u00d7")):
            bx = 3 + 269 - 35 + i * 11
            self.rect(bx, 4.5, 10, 10, fill=CHROME, bevel=True, raised=True)
            if glyph == "\u2630":
                for dy in (3.2, 5.0, 6.8):
                    self.line(bx + 2.0, 4.5 + dy, bx + 8.0, 4.5 + dy, TEXT)
            else:
                self.text(bx + 5, 9.5, glyph, 8.0, TEXT, anchor="mm")

    def lcd(self, x: float, y: float, w: float, h: float) -> None:
        self.rect(x, y, w, h, fill=LCD_BG, bevel=True, raised=False)

    def button(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        label: str,
        active: bool = False,
        size: float = 9.0,
    ) -> None:
        self.rect(x, y, w, h, fill=PANEL if active else CHROME, bevel=True, raised=not active)
        fg = LCD_FG if active else TEXT
        tx = x + 6.0 if active else x + w / 2.0
        if active:
            self.rect(x + 2.5, y + 3.5, 3, 3, fill=LCD_FG)
        self.text(tx, y + h / 2.0, label, size, fg, anchor="mm")

    def transport(self, x: float, y: float, w: float, h: float, icon: str, active: bool = False) -> None:
        self.rect(x, y, w, h, fill=PANEL if active else RAISED, bevel=True, raised=not active)
        fg = LCD_FG if active else TEXT
        cx, cy = x + w / 2.0, y + h / 2.0
        bh = h * 0.40
        bw = bh * 0.72
        tri = lambda pts: self.poly(pts, fg)
        if icon == "play":
            tri([(cx - bw * 0.45, cy - bh), (cx - bw * 0.45, cy + bh), (cx + bw * 0.9, cy)])
        elif icon == "pause":
            for dx in (-bh * 0.55, bh * 0.20):
                self.rect(cx + dx, cy - bh, bh * 0.32, bh * 2.0, fill=fg)
        elif icon == "stop":
            self.rect(cx - bh * 0.8, cy - bh * 0.8, bh * 1.6, bh * 1.6, fill=fg)
        elif icon == "prev":
            self.rect(cx - bh * 1.05, cy - bh, bh * 0.25, bh * 2.0, fill=fg)
            for dx in (-bh * 0.55, bh * 0.20):
                tri([(cx + dx + bw * 0.85, cy - bh), (cx + dx + bw * 0.85, cy + bh), (cx + dx, cy)])
        elif icon == "next":
            for dx in (-bh * 0.65, bh * 0.05):
                tri([(cx + dx, cy - bh), (cx + dx, cy + bh), (cx + dx + bw * 0.85, cy)])
            self.rect(cx + bh * 0.95, cy - bh, bh * 0.25, bh * 2.0, fill=fg)

    def h_slider(
        self,
        x: float,
        y: float,
        w: float,
        norm: float,
        origin: float = 0.0,
        ticks: int = 10,
    ) -> None:
        self.rect(x, y, w, 10, fill=PANEL, bevel=True, raised=False)
        tx, tw = x + 2, w - 4
        pos = tx + max(0.0, min(1.0, norm)) * tw
        zero = tx + max(0.0, min(1.0, origin)) * tw
        self.rect(min(pos, zero), y + 2, abs(pos - zero), 6, fill=LCD_FG)
        for i in range(1, ticks):
            lx = tx + i / ticks * tw
            self.line(lx, y + 1, lx, y + 9, BEVEL_DARK)
        self.rect(pos - 4, y - 1, 8, 12, fill=CHROME, bevel=True, raised=True)

    def v_slider(self, x: float, y: float, w: float, h: float, norm: float) -> None:
        self.rect(x, y, w, h, fill=PANEL, bevel=True, raised=False)
        tx, ty, tw, th = x + 2, y + 2, w - 4, h - 4
        pos = ty + (1.0 - max(0.0, min(1.0, norm))) * th
        mid = ty + th / 2.0
        self.rect(tx, min(pos, mid), tw, abs(pos - mid), fill=LCD_FG)
        for i in range(1, 8):
            ly = ty + i / 8.0 * th
            self.line(x + 1, ly, x + w - 1, ly, BEVEL_DARK)
        self.rect(x - 1, pos - 3, w + 2, 6, fill=CHROME, bevel=True, raised=True)

    def seven_segment(self, x: float, y: float, w: float, h: float, text: str) -> None:
        digit_w = h * 0.50
        digit_h = h - 4.0
        gap = 2.0
        step = digit_w + gap
        colon_w = gap * 2.5
        total_w = 4.0 * digit_w + 3.0 * gap + colon_w
        cx = x + (w - total_w) / 2.0
        top = y + 2.0
        t = digit_w * 0.24
        inset = t * 0.5
        for ch in text:
            if ch == ":":
                mid = cx + colon_w * 0.5
                for dy in (0.32, 0.72):
                    self.draw.ellipse(
                        [p(self.ox + mid - t * 0.6), p(self.oy + top + digit_h * dy - t * 0.6),
                         p(self.ox + mid + t * 0.6), p(self.oy + top + digit_h * dy + t * 0.6)],
                        fill=LCD_FG,
                    )
                cx += colon_w
                continue
            lit = SEGMENTS[int(ch) if ch.isdigit() else 0]
            l, r = cx, cx + digit_w
            m, b = top + digit_h * 0.5, top + digit_h
            segs = (
                [(l + inset, top), (r - inset, top), (r - t, top + t), (l + t, top + t)],
                [(r, top + inset), (r, m - inset), (r - t, m - t), (r - t, top + t)],
                [(r, m + inset), (r - t, m + t), (r - t, b - t), (r, b - inset)],
                [(l + t, b - t), (r - t, b - t), (r - inset, b), (l + inset, b)],
                [(l, m + inset), (l + t, m + t), (l + t, b - t), (l, b - inset)],
                [(l, top + inset), (l + t, top + t), (l + t, m - t), (l, m - inset)],
                [(l + inset, m - t * 0.5), (r - inset, m - t * 0.5), (r - t, m + t * 0.5), (l + t, m + t * 0.5)],
            )
            for pts, on in zip(segs, lit):
                self.poly(pts, LCD_FG if on else LCD_DIM)
            cx += step


def demo_tracks() -> list[tuple[str, str, str]]:
    names: list[tuple[str, str, str]] = []
    durations = ("3:32", "2:08", "4:18", "3:12", "2:46", "3:58")
    if DEMO.is_dir():
        for wav in sorted(DEMO.glob("*.wav")):
            parts = wav.stem.split(" - ")
            if len(parts) >= 3:
                artist, title = parts[0], parts[-1]
            else:
                artist, title = "Unknown", wav.stem
            idx = len(names)
            names.append((artist, title, durations[idx % len(durations)]))
    if not names:
        names = [
            ("Aurora Field", "Neon Sunrise", "3:32"),
            ("Aurora Field", "Glass Horizon", "2:08"),
            ("Boreal Choir", "Ice and Pine", "4:18"),
            ("Boreal Choir", "Still Water", "3:12"),
            ("Copper Kite", "Paper Boat", "2:46"),
            ("Copper Kite", "Sunday Window", "3:58"),
        ]
    return names


def render_main(draw: ImageDraw.ImageDraw, x: float, y: float, tracks: list[tuple[str, str, str]]) -> None:
    w = Window(draw, x, y)
    w.frame("Player", 100)
    w.lcd(3, 19, 62, 30)
    w.seven_segment(3, 19, 62, 21, "00:32")
    w.text(62, 46, "/03:32", 7.0, LCD_FG, mono=True, anchor="rb")
    w.line(66.5, 19, 66.5, 49, BEVEL_DARK)
    w.line(67.5, 19, 67.5, 49, BEVEL_LIGHT)
    w.lcd(68, 19, 204, 30)
    marquee = "Aurora Field - Neon Sunrise   ***   Aurora Field - Neon Sunrise"
    w.text(72, 27, marquee[:33], 9.6, LCD_FG, mono=True)
    # tiny kbps / channel badges in the footer of the LCD well
    w.rect(170, 37.5, 50, 9.5, fill=LCD_BG, bevel=False)
    draw_bevel(draw, w.box(170, 37.5, 50, 9.5), raised=False, light=LCD_DIM, dark=LCD_FG, width=0.5)
    w.text(195, 42.2, "192 kbps", 6.8, LCD_FG, mono=True, anchor="mm")
    w.rect(223, 37.5, 43, 9.5, fill=LCD_BG, bevel=False)
    draw_bevel(draw, w.box(223, 37.5, 43, 9.5), raised=False, light=LCD_DIM, dark=LCD_FG, width=0.5)
    w.text(244.5, 42.2, "STEREO", 6.8, LCD_FG, mono=True, anchor="mm")

    tx = 3
    for icon, tw, active in (
        ("prev", 21, False), ("play", 24, True), ("pause", 21, False),
        ("stop", 21, False), ("next", 21, False),
    ):
        w.transport(tx, 52, tw, 21, icon, active)
        tx += tw + 2
    tx += 2
    for label, bw, active in (
        ("SHUF", 32, False), ("REP", 30, True),
    ):
        w.button(tx, 59, bw, 15, label, active)
        tx += bw + 2
    tx += 2
    for label, bw, active in (
        ("EQ", 22, True), ("PL", 22, True), ("VIS", 26, True),
    ):
        w.button(tx, 59, bw, 15, label, active)
        tx += bw + 2

    w.text(3, 81, "POSBAR", 9.0, TEXT)
    w.h_slider(48, 76, 156, 32.0 / 212.0)
    w.text(210, 81, "00:32/03:32", 8.0, TEXT, mono=True)
    w.text(3, 93, "VOL", 9.0, TEXT)
    w.h_slider(27, 88, 92, 0.78)
    w.text(126, 93, "BAL", 9.0, TEXT)
    w.h_slider(150, 88, 82, 0.58, origin=0.5, ticks=8)


def render_visualizer(draw: ImageDraw.ImageDraw, x: float, y: float) -> None:
    w = Window(draw, x, y)
    w.frame("Visualizer", 69)
    w.lcd(3, 19, 269, 48)
    bw = (269 - 4) / len(SPECTRUM_LEVELS)
    # faint LED grid so the stepped spectrum keeps its 90s matrix feel
    for i in range(len(SPECTRUM_LEVELS)):
        bx = 5 + i * bw + 1
        bar_w = bw - 2
        for b in range(12):
            y1 = 65 - b * 3.5
            w.rect(bx, y1 - 2, bar_w, 2, fill=LCD_DIM)
    for i, level in enumerate(SPECTRUM_LEVELS):
        bx = 5 + i * bw + 1
        bar_w = bw - 2
        blocks = round(min(1.0, level * 1.25) * 12)
        for b in range(blocks):
            y1 = 65 - b * 3.5
            if b >= 10:
                color = (0xFF, 0x2E, 0x20)
            elif b >= 8:
                color = (0xFF, 0x8A, 0x20)
            elif b >= 6:
                color = (0xFF, 0xE0, 0x30)
            else:
                color = LCD_FG
            w.rect(bx, y1 - 2, bar_w, 2, fill=color)
    w.rect(225, 21, 44, 10, fill=LCD_BG, bevel=False)
    w.text(270, 26, "SPECTRUM", 7.0, LCD_FG, mono=True, anchor="rm")


def render_eq(draw: ImageDraw.ImageDraw, x: float, y: float) -> None:
    w = Window(draw, x, y)
    w.frame("Equalizer", 141)
    w.button(3, 19, 26, 14, "ON", True)
    w.button(32, 19, 34, 14, "AUTO", True)
    w.rect(69, 19, 110, 14, fill=CHROME, bevel=True, raised=True)
    w.text(74, 26, "Presets", 9.0, TEXT)
    w.poly([(170, 24), (176, 24), (173, 28)], TEXT)

    w.v_slider(6, 36, 15, 86, 0.62)
    w.text(19, 128, "PREAMP", 8.0, TEXT, mono=True, anchor="mm")
    for mark, my in (("+12", 41), ("0", 79), ("-12", 117)):
        w.text(28, my, mark, 8.0, TEXT, mono=True)
    for i, (label, gain) in enumerate(zip(EQ_LABELS, EQ_GAINS)):
        sx = 50 + i * 21
        w.v_slider(sx, 36, 15, 86, gain)
        w.text(sx + 7.5, 128, label, 8.0, TEXT, mono=True, anchor="mm")


def render_playlist(
    draw: ImageDraw.ImageDraw,
    x: float,
    y: float,
    tracks: list[tuple[str, str, str]],
) -> None:
    w = Window(draw, x, y)
    w.frame("Playlist", 278)
    for i, label in enumerate(("ADD", "REM", "SEL", "LOAD", "SAVE", "MISC")):
        w.button(3 + i * 38, 19, 36, 14, label, False, 8.5)
    w.lcd(3, 36, 269, 240)
    for idx, (artist, title, dur) in enumerate(tracks[:16]):
        row_y = 39 + idx * 13
        active = idx == 0
        fg = (0x00, 0x00, 0x00) if active else LCD_FG
        if active:
            w.rect(5, row_y - 1, 265, 12, fill=LCD_FG)
        line = f"{idx + 1:02d}. {artist} - {title}"
        w.text(8, row_y + 5, line[:34], 10.0, fg, mono=True)
        w.text(267, row_y + 5, f"[{dur}]", 9.0, fg, mono=True, anchor="rm")


def render_taskbar(draw: ImageDraw.ImageDraw, icon: Image.Image) -> None:
    top = 942
    dark_text = (0x10, 0x10, 0x10)
    draw.rectangle([0, c(top), c(W), c(H)], fill=TASKBAR)
    draw.line([(0, c(top)), (c(W), c(top))], fill=BEVEL_LIGHT, width=c(1.25))
    canvas_bevel(draw, (4, top + 5, 78, top + 31), raised=True)
    small = icon.resize((c(16), c(16)), Image.Resampling.LANCZOS)
    draw.bitmap((c(8), c(top + 8)), small)
    draw.text((c(28), c(top + 18)), "Start", font=font(FONT_BOLD, 11), fill=dark_text, anchor="lm")
    draw.line([(c(82), c(top + 4)), (c(82), c(top + 32))], fill=PANEL, width=c(1))
    canvas_bevel(draw, (88, top + 5, 300, top + 31), raised=False)
    task_icon = icon.resize((c(16), c(16)), Image.Resampling.LANCZOS)
    draw.bitmap((c(93), c(top + 8)), task_icon)
    draw.text(
        (c(114), c(top + 18)),
        "Player",
        font=font(FONT_SANS, 10),
        fill=dark_text,
        anchor="lm",
    )
    canvas_bevel(draw, (972, top + 5, 1094, top + 31), raised=False)
    draw.text((c(1033), c(top + 18)), "10:42 PM", font=font(FONT_SANS, 10), fill=dark_text, anchor="mm")


def main() -> None:
    img = Image.new("RGB", (c(W), c(H)), (0x00, 0x80, 0x80))
    draw = ImageDraw.Draw(img)
    icon = Image.open(ICON).convert("RGBA")

    tracks = demo_tracks()
    render_main(draw, 32, 45, tracks)
    render_visualizer(draw, 32, 240)
    render_eq(draw, 32, 381)
    render_playlist(draw, 587, 45, tracks)

    desktop_icon = icon.resize((c(56), c(56)), Image.Resampling.LANCZOS)
    bg = Image.new("RGBA", desktop_icon.size, (0, 0x80, 0x80, 255))
    bg.alpha_composite(desktop_icon)
    img.paste(bg.convert("RGB"), (c(630), c(588)))
    label_font = font(FONT_SANS, 10.5)
    label = "SoundGiraffe"
    lx, ly = c(658), c(662)
    draw.text((lx + c(1), ly + c(1)), label, font=label_font, fill=(0, 0, 0), anchor="mm")
    draw.text((lx, ly), label, font=label_font, fill=(255, 255, 255), anchor="mm")
    render_taskbar(draw, icon)

    out = img.resize((W, H), Image.Resampling.LANCZOS)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    out.save(OUT, "PNG", optimize=True)
    print(f"saved {OUT} ({out.width}x{out.height})")


if __name__ == "__main__":
    main()
