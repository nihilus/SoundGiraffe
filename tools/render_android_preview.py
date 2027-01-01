#!/usr/bin/env python3
"""Render the Android phone and Android Auto UI previews (not live captures)."""

from __future__ import annotations

from pathlib import Path

from render_common_preview import (
    Canvas,
    ROOT,
    draw_battery,
    draw_gear,
    draw_next,
    draw_pause,
    draw_play,
    draw_prev,
    draw_radio,
    draw_repeat,
    draw_search,
    draw_signal,
    draw_sliders,
    draw_star,
    draw_wifi,
    hexrgb,
    mix,
)

PHONE_OUT = ROOT / "docs" / "screenshots" / "android-phone.png"
AUTO_OUT = ROOT / "docs" / "screenshots" / "android-auto.png"


# -- shared Android icon helpers -------------------------------------------

def draw_library_icon(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    # three vertical book/album spines
    heights = (0.62, 0.86, 0.70)
    offsets = (-0.40, -0.04, 0.32)
    for off, hf in zip(offsets, heights):
        w = s * 0.24
        hh = s * hf
        c.rect(cx + s * off - w / 2, cy - hh / 2, w, hh, fill=color, radius=s * 0.08)
    # small diagonal spine to hint at a media library
    c.line([(cx + s * 0.34, cy - s * 0.36), (cx + s * 0.48, cy + s * 0.34)], color, max(1.4, s * 0.14))


def draw_circle_play_icon(c: Canvas, cx: float, cy: float, s: float, color, filled_state: bool = False) -> None:
    c.ellipse(cx, cy, s * 0.48, s * 0.48, outline=color, width=max(1.2, s * 0.13))
    draw_play(c, cx + s * 0.03, cy, s * 0.42, color)


def draw_sync_icon(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.35) -> None:
    r = s * 0.40
    c.arc(cx, cy, r, r, 205, 335, color, width)
    c.poly(
        [
            (cx + r * 0.92, cy - r * 0.38),
            (cx + r * 0.48, cy - r * 0.50),
            (cx + r * 0.84, cy - r * 0.88),
        ],
        fill=color,
    )
    c.arc(cx, cy, r, r, 25, 155, color, width)
    c.poly(
        [
            (cx - r * 0.92, cy + r * 0.38),
            (cx - r * 0.48, cy + r * 0.50),
            (cx - r * 0.84, cy + r * 0.88),
        ],
        fill=color,
    )


def draw_filter_icon(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    lw = max(1.1, s * 0.13)
    for i, (dx, dy) in enumerate(((-0.30, -0.22), (0.22, 0.0), (-0.12, 0.22))):
        y = cy + s * dy
        c.line([(cx - s * 0.46, y), (cx + s * 0.46, y)], color, lw)
        c.ellipse(cx + s * dx, y, s * 0.12, s * 0.12, fill=color)


def draw_chevron_left(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.5) -> None:
    c.line(
        [(cx + s * 0.16, cy - s * 0.42), (cx - s * 0.24, cy), (cx + s * 0.16, cy + s * 0.42)],
        fill=color,
        width=width,
    )


def chip(
    c: Canvas,
    cx: float,
    y: float,
    label: str,
    h: float,
    size: float,
    color,
    fill,
    edge,
    weight: str = "bold",
    tracking: float = 0.4,
    x_right: float | None = None,
) -> tuple[float, float]:
    tw = c.text_width(label, size, weight, tracking)
    w = tw + 22
    x = (x_right - w) if x_right is not None else (cx - w / 2)
    c.rect(x, y, w, h, fill=fill, radius=h / 2, outline=edge, width=1)
    c.text(x + w / 2, y + h / 2, label, size, color, weight, anchor="mm", tracking=tracking)
    return x, w


# -- Android phone ---------------------------------------------------------

def render_phone() -> None:
    W, H, SS = 440, 940, 2
    BG = hexrgb("#151A20")
    CHROME = hexrgb("#1B232D")
    CARD = hexrgb("#232C37")
    HEADER = hexrgb("#1F2935")
    LCD_BG = hexrgb("#0B1118")
    LCD_FG = hexrgb("#6EC8FF")
    ACCENT = hexrgb("#4EA1FF")
    TEXT = hexrgb("#EFF3F8")
    OUTLINE = hexrgb("#34404F")
    BEVEL = hexrgb("#3C4B5D")
    GOLD = hexrgb("#F5B544")
    ON_ACCENT = hexrgb("#06101F")
    MUTED = hexrgb("#96A5B7")
    DIM = hexrgb("#76879C")
    GREEN = hexrgb("#58D68D")

    c = Canvas(W, H, SS, BG)

    # Header + status bar
    c.gradient_rect(0, 0, W, 90, [(0.0, hexrgb("#212D3B")), (1.0, hexrgb("#1B2531"))], radius=0)
    c.line([(0, 89.5), (W, 89.5)], hexrgb("#2C394A"), 1)
    c.text(24, 19, "9:41", 13.5, TEXT, "bold", anchor="lm")
    draw_signal(c, 318, 24, TEXT)
    draw_wifi(c, 350, 26, 13, TEXT, 1.3)
    c.text(398, 19, "74%", 10.5, TEXT, "medium", anchor="rm")
    draw_battery(c, 404, 13, 24, 11, TEXT, 0.74)

    c.paste_icon(22, 40, 36)
    c.text(68, 58, "SoundGiraffe", 19.5, hexrgb("#F4F8FF"), "bold", anchor="lm")
    c.rect(384, 41, 34, 34, fill=hexrgb("#273443"), radius=17, outline=hexrgb("#344355"), width=1)
    draw_search(c, 401, 58, 15, hexrgb("#C8D4E3"), 1.4)

    # Hero Now Playing card
    hx, hy, hw, hh = 16, 100, 408, 414
    c.shadow(hx, hy, hw, hh, 20, blur=18, dy=8, alpha=120)
    c.gradient_rect(
        hx,
        hy,
        hw,
        hh,
        [(0.0, hexrgb("#2C3849")), (0.55, hexrgb("#242E3C")), (1.0, hexrgb("#1D2631"))],
        radius=20,
        outline=hexrgb("#3A4A5F"),
    )
    c.line([(hx + 22, hy + 1.5), (hx + hw - 22, hy + 1.5)], hexrgb("#40526A"), 1)

    c.ellipse(35, 124, 3.5, 3.5, fill=ACCENT)
    c.text(44, 124, "NOW PLAYING", 10.2, hexrgb("#DCE8F8"), "bold", anchor="lm", tracking=1.5)
    chip(
        c,
        0,
        113,
        "PLAYING",
        22,
        8.6,
        hexrgb("#9DCBFF"),
        mix(CARD, ACCENT, 0.20),
        mix(ACCENT, OUTLINE, 0.45),
        weight="bold",
        tracking=0.5,
        x_right=410,
    )

    # album art placeholder
    c.shadow(157, 142, 126, 126, 16, blur=14, dy=6, alpha=130)
    c.paste_art(157, 142, 126, 126, radius=16, variant=0)
    c.rect(157, 142, 126, 126, fill=None, radius=16, outline=hexrgb("#42546B"), width=1)

    c.text(220, 286, "Neon Sunrise", 21.5, hexrgb("#F5F9FF"), "bold", anchor="mm")
    c.text(220, 307, "Aurora Field · Glass Horizon", 11.5, MUTED, "regular", anchor="mm")

    # format chips
    c1_label, c2_label = "FLAC 24-BIT", "STEREO"
    s1 = c.text_width(c1_label, 8.5, "bold", 0.5) + 22
    s2 = c.text_width(c2_label, 8.5, "bold", 0.5) + 22
    total = s1 + 8 + s2
    cx1 = (W - total) / 2 + s1 / 2
    cx2 = (W - total) / 2 + s1 + 8 + s2 / 2
    chip(
        c,
        cx1,
        320,
        c1_label,
        22,
        8.5,
        LCD_FG,
        mix(LCD_BG, LCD_FG, 0.14),
        mix(LCD_FG, OUTLINE, 0.55),
        tracking=0.5,
    )
    chip(
        c,
        cx2,
        320,
        c2_label,
        22,
        8.5,
        GOLD,
        mix(BG, GOLD, 0.14),
        mix(GOLD, OUTLINE, 0.55),
        tracking=0.5,
    )

    # LCD panel
    lx, ly, lw, lh = 30, 354, 380, 76
    c.gradient_rect(
        lx,
        ly,
        lw,
        lh,
        [(0.0, hexrgb("#102132")), (0.45, hexrgb("#0D1824")), (1.0, LCD_BG)],
        radius=8,
        outline=hexrgb("#2C3D50"),
    )
    c.rect(lx + 1.5, ly + 1.5, lw - 3, lh - 3, fill=None, radius=6.5, outline=hexrgb("#213244"), width=1)
    for sy in range(ly + 4, ly + lh - 3, 3):
        c.line([(lx + 8, sy + 0.4), (lx + lw - 8, sy + 0.4)], hexrgb("#14222F"), 0.7)
    c.text(42, 370, "Neon Sunrise", 16.5, LCD_FG, "bold", anchor="lm")
    c.text(42, 388, "Aurora Field — Glass Horizon", 9.5, mix(LCD_FG, LCD_BG, 0.24), "mono", anchor="lm")
    c.text(42, 412, "PLAY 00:32 / 03:32", 8.8, ACCENT, "bold", anchor="lm", tracking=0.3)
    c.text(398, 412, "FLAC · STEREO", 8.2, mix(LCD_FG, LCD_BG, 0.32), "mono", anchor="rm")

    # progress slider
    tx, tw, ty = 30, 380, 446
    c.rect(tx, ty - 2, tw, 4, fill=hexrgb("#354254"), radius=2)
    done = tw * (32.0 / 212.0)
    c.gradient_rect(tx, ty - 2, done, 4, [(0.0, hexrgb("#79C7FF")), (1.0, ACCENT)], radius=2, vertical=False)
    c.ellipse(tx + done, ty, 6.2, 6.2, fill=ACCENT)

    # transport controls
    cy = 479
    from render_common_preview import draw_shuffle

    draw_shuffle(c, 72, cy, 17, MUTED, 1.4)
    draw_prev(c, 136, cy, 18, hexrgb("#E8F1FA"))
    c.shadow(197, cy - 23, 46, 46, 23, blur=14, dy=4, alpha=115, color=(27, 100, 190))
    c.gradient_rect(197, cy - 23, 46, 46, [(0.0, hexrgb("#6ABCFF")), (1.0, ACCENT)], radius=23)
    c.rect(197, cy - 23, 46, 46, fill=None, radius=23, outline=hexrgb("#8BCBFF"), width=1)
    draw_pause(c, 220, cy, 14, ON_ACCENT)
    draw_next(c, 304, cy, 18, hexrgb("#E8F1FA"))
    draw_repeat(c, 368, cy, 17, ACCENT, 1.4)

    # search bar
    c.shadow(16, 528, 408, 40, 18, blur=10, dy=4, alpha=70)
    c.rect(16, 526, 408, 40, fill=CARD, radius=18, outline=OUTLINE, width=1)
    draw_search(c, 37, 546, 15, MUTED, 1.3)
    c.text(57, 546, "Search tracks, artists, albums…", 12.2, hexrgb("#8F9EB1"), "regular", anchor="lm")
    draw_filter_icon(c, 401, 546, 15, MUTED)

    # Material tabs
    tabs = [("Tracks", 20, True), ("Artists", 104, False), ("Albums", 184, False), ("Genres", 266, False), ("Playlists", 346, False)]
    ty_tabs = 589
    for label, x, active in tabs:
        c.text(x, ty_tabs, label, 11.5, ACCENT if active else MUTED, "bold" if active else "medium", anchor="lm")
        if active:
            tw_lab = c.text_width(label, 11.5, "bold")
            c.rect(x, 601, tw_lab, 2.6, fill=ACCENT, radius=1.3)

    # track list card
    lx2, ly2, lw2, lh2 = 16, 616, 408, 224
    c.shadow(lx2, ly2 + 2, lw2, lh2, 16, blur=12, dy=6, alpha=80)
    c.rect(lx2, ly2, lw2, lh2, fill=hexrgb("#1E2733"), radius=16, outline=hexrgb("#314052"), width=1)
    rows = [
        ("Neon Sunrise", "Aurora Field · Glass Horizon", "3:32", 5, 0),
        ("Glass Horizon", "Aurora Field · Glass Horizon", "2:08", 4, 0),
        ("Ice and Pine", "Boreal Choir · Still Water", "4:18", 5, 1),
        ("Still Water", "Boreal Choir · Still Water", "3:12", 4, 1),
    ]
    for i, (title, sub, dur, rating, variant) in enumerate(rows):
        ry = ly2 + i * 56
        cyr = ry + 28
        if i == 0:
            c.rect(lx2 + 1, ry + 1, lw2 - 2, 54, fill=hexrgb("#253449"), radius=15)
            c.rect(lx2 + 1, ry + 11, 3, 34, fill=ACCENT, radius=1.5)
        if i > 0:
            c.line([(78, ry), (406, ry)], hexrgb("#2A3747"), 1)
        c.shadow(28, cyr - 19, 38, 38, 10, blur=6, dy=2, alpha=70)
        c.paste_art(28, cyr - 19, 38, 38, radius=10, variant=variant)
        c.rect(28, cyr - 19, 38, 38, fill=None, radius=10, outline=hexrgb("#3C4C61"), width=1)
        c.text(78, cyr - 9, title, 13.2, hexrgb("#F2F6FC"), "bold", anchor="lm")
        c.text(78, cyr + 10, sub, 10.0, MUTED, "regular", anchor="lm")
        c.text(410, cyr - 9, dur, 10.0, MUTED, "medium", anchor="rm")
        for s in range(5):
            sx = 406 - (4 - s) * 10.4
            if s < rating:
                draw_star(c, sx, cyr + 10, 4.4, GOLD, True)
            else:
                draw_star(c, sx, cyr + 10, 4.4, mix(GOLD, BG, 0.62), False, 1.0)

    # floating bottom navigation pill
    nx, ny, nw, nh = 16, 854, 408, 60
    c.shadow(nx, ny, nw, nh, 30, blur=18, dy=8, alpha=150)
    c.gradient_rect(nx, ny, nw, nh, [(0.0, hexrgb("#222E3D")), (1.0, HEADER)], radius=30, outline=hexrgb("#3A475A"))
    c.line([(nx + 26, ny + 1.2), (nx + nw - 26, ny + 1.2)], hexrgb("#2D3B4C"), 1)
    items = [
        ("Library", "library", True),
        ("Playing", "playing", False),
        ("Radio", "radio", False),
        ("EQ", "eq", False),
        ("Sync", "sync", False),
        ("Settings", "settings", False),
    ]
    for i, (label, kind, active) in enumerate(items):
        cx = nx + 34 + i * 68
        if active:
            c.rect(cx - 19, ny + 8, 38, 27, fill=hexrgb("#29435F"), radius=13.5, outline=hexrgb("#3A618B"), width=1)
        col = ACCENT if active else hexrgb("#95A3B4")
        iy = ny + 21
        if kind == "library":
            draw_library_icon(c, cx, iy, 16, col)
        elif kind == "playing":
            draw_circle_play_icon(c, cx, iy, 17, col)
        elif kind == "radio":
            draw_radio(c, cx, iy, 17, col, 1.3)
        elif kind == "eq":
            draw_sliders(c, cx, iy, 17, col, 1.3)
        elif kind == "sync":
            draw_sync_icon(c, cx, iy, 17, col, 1.3)
        else:
            draw_gear(c, cx, iy, 17, col, HEADER)
        c.text(cx, ny + 46, label, 8.2, ACCENT if active else hexrgb("#91A0B0"), "bold" if active else "medium", anchor="mm")

    # gesture bar
    c.rect(161, 927, 118, 4, fill=hexrgb("#3A4656"), radius=2)
    c.finish(PHONE_OUT, BG)


# -- Android Auto ----------------------------------------------------------

def render_auto() -> None:
    W, H, SS = 1024, 640, 2
    BG = hexrgb("#0D131B")
    TOP = hexrgb("#0A0F16")
    CARD = hexrgb("#1A2431")
    HEADER_TOP = hexrgb("#1C2735")
    HEADER_BOT = hexrgb("#161F29")
    EDGE = hexrgb("#2A394B")
    ACTIVE_TOP = hexrgb("#20324A")
    ACTIVE_BOT = hexrgb("#1A2738")
    ACTIVE_EDGE = hexrgb("#3D6498")
    ACCENT = hexrgb("#4EA1FF")
    ACCENT_LIGHT = hexrgb("#8CC8FF")
    TEXT = hexrgb("#F0F4FA")
    MUTED = hexrgb("#94A4B8")
    DIM = hexrgb("#74879E")
    GOLD = hexrgb("#F5B544")
    GREEN = hexrgb("#58D68D")

    c = Canvas(W, H, SS, BG)

    # status bar
    c.rect(0, 0, W, 36, fill=TOP)
    c.text(24, 18, "9:41", 13.5, TEXT, "bold", anchor="lm")
    draw_signal(c, 886, 23, TEXT)
    draw_wifi(c, 918, 25, 13, TEXT, 1.3)
    c.text(958, 18, "74%", 11.5, TEXT, "medium", anchor="rm")
    draw_battery(c, 966, 12, 24, 12, TEXT, 0.74)

    # app header
    c.gradient_rect(0, 36, W, 70, [(0.0, HEADER_TOP), (1.0, HEADER_BOT)], radius=0)
    c.line([(0, 105.5), (W, 105.5)], hexrgb("#2B394B"), 1)
    c.paste_icon(24, 47, 48)
    c.text(86, 71, "SoundGiraffe", 25, hexrgb("#F5F8FD"), "bold", anchor="lm")
    # synced chip
    c.rect(914, 57, 86, 28, fill=hexrgb("#1E332E"), radius=14, outline=hexrgb("#355E4B"), width=1)
    c.ellipse(930, 71, 3.2, 3.2, fill=GREEN)
    c.text(940, 71, "Synced", 11.2, hexrgb("#A7E4BF"), "bold", anchor="lm")

    # section header
    c.text(24, 128, "LIBRARY", 11.0, hexrgb("#7FA9E8"), "bold", anchor="lm", tracking=1.5)
    c.text(1000, 128, "6 tracks", 11.5, MUTED, "regular", anchor="rm")

    tracks = [
        ("Neon Sunrise", "Aurora Field — Glass Horizon", "3:32", 5, 0),
        ("Glass Horizon", "Aurora Field — Glass Horizon", "2:08", 4, 0),
        ("Ice and Pine", "Boreal Choir — Still Water", "4:18", 5, 1),
        ("Still Water", "Boreal Choir — Still Water", "3:12", 4, 1),
        ("Paper Boat", "Copper Kite — Sunday Window", "2:46", 3, 2),
    ]
    y0 = 148
    row_h = 76
    gap = 8
    for i, (title, sub, dur, rating, variant) in enumerate(tracks):
        ry = y0 + i * (row_h + gap)
        cy = ry + row_h / 2
        active = i == 0
        if active:
            c.shadow(24, ry + 2, 976, row_h, 16, blur=10, dy=5, alpha=90, color=(10, 40, 80))
            c.gradient_rect(
                24,
                ry,
                976,
                row_h,
                [(0.0, ACTIVE_TOP), (1.0, ACTIVE_BOT)],
                radius=16,
                outline=ACTIVE_EDGE,
            )
            c.rect(24, ry + 18, 4, 40, fill=ACCENT, radius=2)
        else:
            c.rect(24, ry, 976, row_h, fill=CARD, radius=16, outline=EDGE, width=1)
        c.paste_art(42, cy - 26, 52, 52, radius=11, variant=variant)
        c.rect(42, cy - 26, 52, 52, fill=None, radius=11, outline=hexrgb("#3A4A5F"), width=1)
        title_color = hexrgb("#F4F8FF") if active else hexrgb("#EAF0F8")
        c.text(110, cy - 11, title, 17, title_color, "bold", anchor="lm")
        if active:
            tw = c.text_width(title, 17, "bold")
            x_chip = 110 + tw + 12
            c.rect(x_chip, cy - 21, 62, 19, fill=mix(ACCENT, CARD, 0.20), radius=9.5, outline=mix(ACCENT, EDGE, 0.35), width=1)
            c.text(x_chip + 31, cy - 11, "PLAYING", 7.8, ACCENT_LIGHT, "bold", anchor="mm", tracking=0.4)
        c.text(110, cy + 13, sub, 12.5, MUTED, "regular", anchor="lm")
        c.text(982, cy - 10, dur, 12.5, hexrgb("#AAB8CA"), "medium", anchor="rm")
        for s in range(5):
            sx = 977 - (4 - s) * 13.0
            if s < rating:
                draw_star(c, sx, cy + 14, 5.2, GOLD, True)
            else:
                draw_star(c, sx, cy + 14, 5.2, mix(GOLD, CARD, 0.62), False, 1.0)

    # bottom bar
    c.gradient_rect(0, 576, W, 64, [(0.0, hexrgb("#151E29")), (1.0, hexrgb("#111821"))], radius=0)
    c.line([(0, 576.5), (W, 576.5)], hexrgb("#2A3749"), 1)
    c.rect(24, 593, 104, 30, fill=hexrgb("#1B2532"), radius=15, outline=hexrgb("#2D3C4E"), width=1)
    draw_chevron_left(c, 44, 608, 11, hexrgb("#DCE6F2"), 1.5)
    c.text(60, 608, "Back", 12.5, hexrgb("#DCE6F2"), "bold", anchor="lm")
    c.text(512, 609, "SoundGiraffe · Library", 12.5, hexrgb("#8BA0B8"), "medium", anchor="mm")
    c.rect(966, 591, 34, 34, fill=hexrgb("#1B2532"), radius=17, outline=hexrgb("#2D3C4E"), width=1)
    draw_gear(c, 983, 608, 16, hexrgb("#C6D3E5"), hexrgb("#1B2532"))

    c.finish(AUTO_OUT, BG)


def main() -> None:
    render_phone()
    render_auto()


if __name__ == "__main__":
    main()
