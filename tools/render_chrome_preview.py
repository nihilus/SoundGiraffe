#!/usr/bin/env python3
"""Render the Chrome skin desktop preview (UI preview, not a live capture)."""

from __future__ import annotations

import math

from render_common_preview import (
    Canvas,
    ROOT,
    draw_chevron_down,
    draw_next,
    draw_pause,
    draw_play,
    draw_prev,
    draw_stop,
    hexrgb,
    mix,
)

OUT = ROOT / "docs" / "screenshots" / "desktop-chrome.png"
W, H = 1100, 980
SS = 2

BACKDROP = hexrgb("#6E727A")
CHROME = hexrgb("#6E727A")
PANEL = hexrgb("#8A8F98")
PANEL_TOP = hexrgb("#9AA0A9")
PANEL_BOT = hexrgb("#858B95")
BEVEL_LIGHT = hexrgb("#C8CED8")
BEVEL_DARK = hexrgb("#363940")
TITLEBAR_TOP = hexrgb("#4D5766")
TITLEBAR_BOT = hexrgb("#3F4855")
TITLEBAR_TEXT = hexrgb("#F4F7FB")
LCD_BG = hexrgb("#0A120A")
LCD_FG = hexrgb("#5BEB5B")
ACCENT = hexrgb("#7AD675")
INK = hexrgb("#1B222B")
INK_DIM = hexrgb("#4C5663")
DARK_EDGE = hexrgb("#1E252D")


def bevel(c: Canvas, x: float, y: float, w: float, h: float, raised: bool = True, radius: float = 2.0) -> None:
    hi, lo = (BEVEL_LIGHT, BEVEL_DARK) if raised else (BEVEL_DARK, BEVEL_LIGHT)
    # top + left highlight, bottom + right shadow
    c.line([(x + radius, y + 0.5), (x + w - radius, y + 0.5)], hi, 1.1)
    c.line([(x + 0.5, y + radius), (x + 0.5, y + h - radius)], hi, 1.1)
    c.line([(x + radius, y + h - 0.5), (x + w - radius, y + h - 0.5)], lo, 1.1)
    c.line([(x + w - 0.5, y + radius), (x + w - 0.5, y + h - radius)], lo, 1.1)


def chrome_button(
    c: Canvas,
    x: float,
    y: float,
    w: float,
    h: float,
    label: str | None = None,
    active: bool = False,
    icon: str | None = None,
    size: float = 9.4,
) -> None:
    if active:
        fill = mix(CHROME, LCD_BG, 0.35)
        c.rect(x, y, w, h, fill=fill, radius=2)
        bevel(c, x, y, w, h, raised=False, radius=2)
        fg = mix(ACCENT, (255, 255, 255), 0.18)
    else:
        fill = mix(CHROME, (255, 255, 255), 0.06)
        c.rect(x, y, w, h, fill=fill, radius=2)
        bevel(c, x, y, w, h, raised=True, radius=2)
        fg = TITLEBAR_TEXT
    if icon:
        cx, cy = x + w / 2, y + h / 2
        if icon == "prev":
            draw_prev(c, cx, cy, 14, fg)
        elif icon == "play":
            draw_play(c, cx + 0.5, cy, 14, ACCENT if active else fg)
        elif icon == "pause":
            draw_pause(c, cx, cy, 13, fg)
        elif icon == "stop":
            draw_stop(c, cx, cy, 13, fg)
        elif icon == "next":
            draw_next(c, cx, cy, 14, fg)
    if label:
        c.text(x + w / 2, y + h / 2 + 0.2, label, size, fg, "bold", anchor="mm")


def h_slider(
    c: Canvas,
    x: float,
    y: float,
    w: float,
    norm: float,
    origin: float = 0.0,
) -> None:
    track_h = 9
    c.rect(x, y - track_h / 2, w, track_h, fill=hexrgb("#3E434B"), radius=3)
    bevel(c, x, y - track_h / 2, w, track_h, raised=False, radius=3)
    tx = x + 2
    tw = w - 4
    zero = tx + max(0.0, min(1.0, origin)) * tw
    pos = tx + max(0.0, min(1.0, norm)) * tw
    lo, hi = sorted((zero, pos))
    if hi - lo > 0.5:
        c.rect(lo, y - 2.5, hi - lo, 5, fill=ACCENT, radius=2)
    # ticks
    for i in range(1, 10):
        lx = tx + i / 10.0 * tw
        c.line([(lx, y - 4.5), (lx, y + 4.5)], hexrgb("#2D3238"), 0.8)
    # thumb
    px = x + 6 + max(0.0, min(1.0, norm)) * (w - 12) - 6
    c.rect(px, y - 10, 12, 20, fill=hexrgb("#7B8089"), radius=2)
    bevel(c, px, y - 10, 12, 20, raised=True, radius=2)
    c.line([(px + 3, y), (px + 9, y)], hexrgb("#DDE2EA"), 1.0)


def v_slider(c: Canvas, cx: float, y0: float, y1: float, gain: float) -> None:
    track_w = 9
    x = cx - track_w / 2
    h = y1 - y0
    c.rect(x, y0, track_w, h, fill=hexrgb("#3E434B"), radius=3)
    bevel(c, x, y0, track_w, h, raised=False, radius=3)
    for i in range(1, 8):
        ly = y0 + i / 8.0 * h
        c.line([(x + 1, ly), (x + track_w - 1, ly)], hexrgb("#2D3238"), 0.8)
    pos = y1 - max(0.0, min(1.0, gain)) * (h - 8) - 4
    c.rect(x + 2, pos, track_w - 4, y1 - pos - 1, fill=ACCENT, radius=2)
    c.rect(cx - 11, pos - 6, 22, 12, fill=hexrgb("#7B8089"), radius=2)
    bevel(c, cx - 11, pos - 6, 22, 12, raised=True, radius=2)
    c.line([(cx - 6, pos), (cx + 6, pos)], hexrgb("#E0E5ED"), 1.1)


def draw_titlebar(c: Canvas) -> None:
    c.gradient_rect(24, 24, 1052, 28, [(0.0, TITLEBAR_TOP), (1.0, TITLEBAR_BOT)], radius=2, outline=hexrgb("#2F3741"))
    c.line([(27, 25.5), (1073, 25.5)], hexrgb("#6A7687"), 1.0)
    c.paste_icon(36, 28, 20)
    c.text(64, 38.2, "Player", 13.6, TITLEBAR_TEXT, "bold", anchor="lm")
    # close button
    bx, by, bw, bh = 1046, 28, 22, 20
    c.rect(bx, by, bw, bh, fill=hexrgb("#586273"), radius=2)
    bevel(c, bx, by, bw, bh, raised=True, radius=2)
    ox, oy = bx + bw / 2, by + bh / 2
    c.line([(ox - 4.2, oy - 4.2), (ox + 4.2, oy + 4.2)], hexrgb("#EDF1F7"), 1.4)
    c.line([(ox + 4.2, oy - 4.2), (ox - 4.2, oy + 4.2)], hexrgb("#EDF1F7"), 1.4)


def draw_lcd(c: Canvas) -> None:
    x, y, w, h = 42, 68, 1016, 86
    c.gradient_rect(x, y, w, h, [(0.0, hexrgb("#0C170D")), (1.0, hexrgb("#081008"))], radius=4, outline=hexrgb("#2E3A30"))
    # inner bevel line
    c.rect(x + 1, y + 1, w - 2, h - 2, fill=None, radius=3, outline=hexrgb("#263127"), width=1)
    # scanlines
    for sy in range(int(y) + 6, int(y + h) - 2, 3):
        c.line([(x + 4, sy + 0.3), (x + w - 4, sy + 0.3)], hexrgb("#0C190E"), 0.7)
    c.paste_art(54, 82, 58, 58, radius=7, variant=0)
    c.rect(54, 82, 58, 58, fill=None, radius=7, outline=hexrgb("#3E6B43"), width=1)
    c.text(126, 94, "Neon Sunrise", 22, LCD_FG, "bold", anchor="lm")
    sub_color = mix(LCD_FG, LCD_BG, 0.16)
    c.text(126, 116, "Aurora Field — Glass Horizon", 12.5, sub_color, "medium", anchor="lm")
    c.text(126, 137, "PLAYING", 8.8, ACCENT, "bold", anchor="lm", tracking=1.05)
    c.text(192, 137, "0:32 / 3:32", 10, sub_color, "mono", anchor="lm")
    # tiny LCD readout + mini spectrum
    c.text(1044, 84, "FLAC 24-BIT  ·  STEREO", 9.2, mix(LCD_FG, LCD_BG, 0.30), "mono", anchor="rm")
    bars = 28
    bx0, bx1 = 760, 1044
    base_y = 140
    max_h = 38
    slot = (bx1 - bx0) / bars
    for i in range(bars):
        t = i / (bars - 1)
        level = 0.30 + 0.42 * abs(
            math.sin(i * 1.31 + 0.4) * 0.6
            + math.sin(i * 0.47 + 1.2) * 0.4
        ) + 0.18 * abs(math.sin(i * 2.8))
        hgt = max(3.0, min(1.0, level) * max_h)
        bw = max(3.0, slot - 2.6)
        bx = bx0 + i * slot + 1.3
        c.rect(bx, base_y - hgt, bw, hgt, fill=mix(LCD_BG, LCD_FG, 0.55 + 0.25 * t), radius=1)


def draw_controls(c: Canvas) -> None:
    y = 162
    chrome_button(c, 42, y, 38, 34, icon="prev")
    chrome_button(c, 84, y, 42, 34, icon="play", active=True)
    chrome_button(c, 130, y, 36, 34, icon="pause")
    chrome_button(c, 170, y, 36, 34, icon="stop")
    chrome_button(c, 210, y, 38, 34, icon="next")

    tx = 262
    for label, bw, active in (
        ("SHUF", 52, False),
        ("REP", 48, True),
        ("EQ", 38, True),
        ("PL", 38, True),
        ("VIS", 42, True),
    ):
        chrome_button(c, tx, y + 2, bw, 30, label=label, active=active)
        tx += bw + 4

    # sliders right side
    c.text(560, 179, "VOL", 10.2, INK, "bold", anchor="lm", tracking=0.8)
    h_slider(c, 594, 179, 194, 0.78)
    c.text(798, 179, "72%", 9.4, INK_DIM, "mono", anchor="lm")
    c.text(838, 179, "BAL", 10.2, INK, "bold", anchor="lm", tracking=0.8)
    h_slider(c, 874, 179, 176, 0.57, origin=0.5)


def draw_spectrum(c: Canvas) -> None:
    x, y, w, h = 42, 208, 1016, 114
    c.gradient_rect(x, y, w, h, [(0.0, hexrgb("#0B160C")), (1.0, hexrgb("#071008"))], radius=4, outline=hexrgb("#2E3A30"))
    c.rect(x + 1, y + 1, w - 2, h - 2, fill=None, radius=3, outline=hexrgb("#243025"), width=1)
    for gy in range(int(y) + 22, int(y + h) - 8, 22):
        c.line([(x + 8, gy + 0.5), (x + w - 8, gy + 0.5)], hexrgb("#0F2413"), 0.8)
    c.text(54, 221, "SPECTRUM", 9.0, mix(LCD_FG, LCD_BG, 0.28), "mono", anchor="lm", tracking=0.9)
    c.text(1046, 221, "STEREO", 8.6, mix(LCD_FG, LCD_BG, 0.36), "mono", anchor="rm", tracking=0.8)

    bars = 48
    x0, x1 = 54, 1046
    base_y = 314
    slot = (x1 - x0) / bars
    bw = max(8.0, slot - 7.6)
    levels = []
    for i in range(bars):
        t = i / bars
        level = 0.22 + 0.48 * abs(math.sin(i * 0.52 + 0.3)) * (0.65 + 0.35 * abs(math.cos(i * 0.21)))
        level += 0.22 * abs(math.sin(i * 1.33 + 1.1)) * (0.35 + 0.65 * (1.0 - t))
        levels.append(max(0.12, min(0.97, level)))
    for i, level in enumerate(levels):
        bh = level * 82.0
        bx = x0 + i * slot + (slot - bw) / 2.0
        top = base_y - bh
        c.gradient_rect(
            bx,
            top,
            bw,
            bh,
            [(0.0, hexrgb("#B9FFB9")), (0.22, hexrgb("#6BF26B")), (1.0, hexrgb("#2B9438"))],
            radius=1.5,
        )
        # faint bottom cap / shadow
        c.rect(bx, base_y - 2.5, bw, 2.5, fill=hexrgb("#37A844"), radius=1.0)
    c.line([(x + 10, base_y + 0.5), (x + w - 10, base_y + 0.5)], hexrgb("#1B3A21"), 1.0)


def draw_eq(c: Canvas) -> None:
    x, y, w, h = 42, 334, 1016, 264
    c.gradient_rect(x, y, w, h, [(0.0, PANEL_TOP), (1.0, PANEL_BOT)], radius=4, outline=hexrgb("#4A515A"))
    c.line([(x + 5, y + 1.2), (x + w - 5, y + 1.2)], hexrgb("#D1D7E0"), 1.0)
    c.line([(x + 5, y + h - 1.2), (x + w - 5, y + h - 1.2)], hexrgb("#5E6570"), 1.0)

    c.text(58, 362, "10-Band Equalizer", 14.6, INK, "bold", anchor="lm")
    chrome_button(c, 234, 349, 48, 26, label="ON", active=True)
    chrome_button(c, 287, 349, 54, 26, label="AUTO", active=True)
    bx, by, bw, bh = 347, 349, 106, 26
    c.rect(bx, by, bw, bh, fill=mix(CHROME, (255, 255, 255), 0.06), radius=2)
    bevel(c, bx, by, bw, bh, raised=True, radius=2)
    c.text(bx + 12, by + bh / 2, "Presets", 9.4, TITLEBAR_TEXT, "bold", anchor="lm")
    draw_chevron_down(c, bx + bw - 16, by + bh / 2, 8, TITLEBAR_TEXT, 1.4)

    # horizontal preamp / balance / crossfade
    c.text(62, 401, "Preamp", 10.4, INK, "bold", anchor="lm")
    h_slider(c, 124, 401, 260, 0.54)
    c.text(424, 401, "Balance", 10.4, INK, "bold", anchor="lm")
    h_slider(c, 486, 401, 260, 0.56, origin=0.5)
    c.text(786, 401, "Crossfade s", 10.4, INK, "bold", anchor="lm")
    h_slider(c, 880, 401, 160, 0.25)

    # dB legend
    for label, yy in (("+12", 444), ("0", 489), ("-12", 534)):
        c.text(76, yy, label, 8.2, hexrgb("#4B535E"), "mono", anchor="lm")

    bands = ("60", "170", "310", "600", "1K", "3K", "6K", "12K", "14K", "16K")
    gains = (0.58, 0.52, 0.46, 0.42, 0.48, 0.54, 0.62, 0.68, 0.74, 0.80)
    for i, (label, gain) in enumerate(zip(bands, gains)):
        cx = 138 + i * 92
        v_slider(c, cx, 432, 540, gain)
        c.text(cx, 558, label, 9.4, INK, "mono", anchor="mm")


def draw_playlist(c: Canvas) -> None:
    x, y, w, h = 42, 610, 1016, 330
    c.gradient_rect(x, y, w, h, [(0.0, PANEL_TOP), (1.0, PANEL_BOT)], radius=4, outline=hexrgb("#4A515A"))
    c.line([(x + 5, y + 1.2), (x + w - 5, y + 1.2)], hexrgb("#D1D7E0"), 1.0)
    c.line([(x + 5, y + h - 1.2), (x + w - 5, y + h - 1.2)], hexrgb("#5E6570"), 1.0)

    c.text(58, 636, "Playlist", 14.6, INK, "bold", anchor="lm")
    bx = 182
    for label, bw in (("Add Files", 86), ("Load M3U", 84), ("Save M3U", 88), ("Clear", 62)):
        chrome_button(c, bx, 623, bw, 26, label=label, size=9.2)
        bx += bw + 6
    c.text(1040, 636, "6 tracks · 19:54", 10.4, INK_DIM, "medium", anchor="rm")

    px, py, pw, ph = 56, 660, 988, 272
    c.gradient_rect(px, py, pw, ph, [(0.0, hexrgb("#202730")), (1.0, hexrgb("#1A2028"))], radius=4, outline=hexrgb("#444B54"))
    c.line([(px + 4, py + 1.5), (px + pw - 4, py + 1.5)], hexrgb("#121820"), 1.0)

    tracks = [
        ("01", "Neon Sunrise", "Aurora Field", "Glass Horizon", "3:32"),
        ("02", "Glass Horizon", "Aurora Field", "Glass Horizon", "2:08"),
        ("03", "Ice and Pine", "Boreal Choir", "Still Water", "4:18"),
        ("04", "Still Water", "Boreal Choir", "Still Water", "3:12"),
        ("05", "Paper Boat", "Copper Kite", "Sunday Window", "2:46"),
        ("06", "Sunday Window", "Copper Kite", "Sunday Window", "3:58"),
    ]
    row_x, row_w, row_h = 64, 972, 36
    for i, (num, title, artist, album, dur) in enumerate(tracks):
        ry = 668 + i * 38
        if i == 0:
            c.gradient_rect(row_x, ry, row_w, row_h, [(0.0, hexrgb("#86E280")), (1.0, hexrgb("#70CE6B"))], radius=4, outline=hexrgb("#58B253"))
            fg = hexrgb("#0B180D")
            sub = hexrgb("#17321B")
            strong = "bold"
        else:
            fill = hexrgb("#232B34") if i % 2 == 1 else hexrgb("#1F262E")
            c.rect(row_x, ry, row_w, row_h, fill=fill, radius=4, outline=hexrgb("#2D3640"), width=1)
            fg = hexrgb("#E6EDF5")
            sub = hexrgb("#A5B2C1")
            strong = "medium"
        cy = ry + row_h / 2
        c.text(78, cy, f"{num}.", 10.2, sub, "mono", anchor="lm")
        c.text(112, cy, title, 12.8, fg, strong, anchor="lm")
        c.text(476, cy, artist, 12.0, sub, "regular", anchor="lm")
        c.text(680, cy, album, 12.0, sub, "regular", anchor="lm")
        c.text(1024, cy, dur, 10.8, sub, "mono", anchor="rm")

    c.text(72, 916, "6 tracks · 19:54 total", 9.6, mix(ACCENT, LCD_BG, 0.25), "mono", anchor="lm")
    c.text(1030, 916, "M3U · XSPF · PLS · SGPL", 9.2, hexrgb("#7F94A8"), "mono", anchor="rm")


def main() -> None:
    c = Canvas(W, H, SS, BACKDROP)
    # Window shadow and metallic chassis
    c.shadow(16, 20, 1068, 946, 4, blur=14, dy=6, alpha=70)
    c.rect(16, 16, 1068, 948, fill=CHROME, radius=4, outline=BEVEL_DARK, width=1)
    c.rect(18, 18, 1064, 944, fill=PANEL, radius=3)
    # bright top / left bevel and dark bottom / right bevel
    c.line([(20, 17.4), (1080, 17.4)], BEVEL_LIGHT, 1.2)
    c.line([(17.4, 20), (17.4, 960)], BEVEL_LIGHT, 1.2)
    c.line([(20, 962.6), (1080, 962.6)], BEVEL_DARK, 1.2)
    c.line([(1082.6, 20), (1082.6, 960)], BEVEL_DARK, 1.2)

    draw_titlebar(c)
    draw_lcd(c)
    draw_controls(c)
    draw_spectrum(c)
    draw_eq(c)
    draw_playlist(c)
    c.finish(OUT, BACKDROP)


if __name__ == "__main__":
    main()
