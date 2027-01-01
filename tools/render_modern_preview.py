#!/usr/bin/env python3
"""Render the Modern Dark desktop preview (UI preview, not a live capture)."""

from __future__ import annotations

from pathlib import Path

from render_common_preview import (
    Canvas,
    ROOT,
    draw_check,
    draw_chevron_down,
    draw_chevron_right,
    draw_clock,
    draw_gear,
    draw_heart,
    draw_menu,
    draw_note,
    draw_pause,
    draw_play,
    draw_prev,
    draw_next,
    draw_radio,
    draw_repeat,
    draw_search,
    draw_shuffle,
    draw_sliders,
    draw_star,
    draw_volume,
    hexrgb,
    mix,
)

OUT = ROOT / "docs" / "screenshots" / "desktop-modern-dark.png"
W, H = 1440, 900
SS = 2

BG = hexrgb("#171D27")
HEADER_TOP = hexrgb("#161E2A")
HEADER_BOT = hexrgb("#131922")
SIDEBAR = hexrgb("#121820")
SIDEBAR_LINE = hexrgb("#253145")
CARD = hexrgb("#1D2532")
CARD_EDGE = hexrgb("#2B374B")
ROW = hexrgb("#1A2230")
ROW_EDGE = hexrgb("#222E40")
ROW_ACTIVE_TOP = hexrgb("#273C61")
ROW_ACTIVE_BOT = hexrgb("#20304E")
ROW_ACTIVE_EDGE = hexrgb("#3B5A94")
TEXT = hexrgb("#EDF2FA")
TEXT_SOFT = hexrgb("#D0DCEC")
TEXT_MUTED = hexrgb("#96A5BD")
TEXT_DIM = hexrgb("#7587A1")
ACCENT = hexrgb("#5B8CFF")
ACCENT_LIGHT = hexrgb("#9DBBFF")
ACCENT_SOFT = hexrgb("#223252")
ACCENT_EDGE = hexrgb("#3B5B93")
STAR = hexrgb("#FFC157")
STAR_OFF = hexrgb("#46556C")
GREEN = hexrgb("#56D68D")
SURFACE_INPUT = hexrgb("#1D2634")
INPUT_EDGE = hexrgb("#2C394E")
PILL_BG = hexrgb("#1D2634")
PILL_EDGE = hexrgb("#2D3A4F")


def draw_icon_note(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    draw_note(c, cx, cy, s, color)


def action_pill(c: Canvas, x: float, y: float, label: str, dot: tuple[int, int, int] | None = None) -> float:
    size = 12.5
    h = 30
    pad_l = 12
    pad_r = 12
    tw = c.text_width(label, size, "medium")
    dot_w = 12 if dot is not None else 0
    gap = 6 if dot is not None else 0
    w = pad_l + dot_w + gap + tw + pad_r
    c.rect(x, y, w, h, fill=PILL_BG, radius=h / 2, outline=PILL_EDGE, width=1)
    tx = x + pad_l
    if dot is not None:
        c.ellipse(tx + 4, y + h / 2, 3.5, 3.5, fill=dot)
        tx += dot_w + gap
    c.text(tx, y + h / 2, label, size, TEXT_SOFT, "medium", anchor="lm")
    return x + w


def chevron_pill(c: Canvas, x: float, y: float, label: str, width: float | None = None) -> float:
    h = 30
    size = 12.5
    tw = c.text_width(label, size, "medium")
    w = width if width is not None else 14 + tw + 10 + 12 + 12
    c.rect(x, y, w, h, fill=PILL_BG, radius=h / 2, outline=PILL_EDGE, width=1)
    c.text(x + 14, y + h / 2, label, size, TEXT_SOFT, "medium", anchor="lm")
    draw_chevron_down(c, x + w - 18, y + h / 2, 8, TEXT_MUTED, 1.4)
    return x + w


def small_chip(
    c: Canvas,
    x_right: float,
    y: float,
    label: str,
    fill: tuple[int, int, int],
    edge: tuple[int, int, int],
    color: tuple[int, int, int],
    height: float = 24.0,
    size: float = 11.0,
    icon: str | None = None,
) -> float:
    tw = c.text_width(label, size, "medium")
    icon_w = 12 if icon else 0
    gap = 5 if icon else 0
    pad = 11
    w = pad * 2 + icon_w + gap + tw
    x = x_right - w
    c.rect(x, y, w, height, fill=fill, radius=height / 2, outline=edge, width=1)
    tx = x + pad
    cy = y + height / 2
    if icon == "star":
        draw_star(c, tx + 5, cy, 4.8, color, True)
        tx += gap + icon_w
    elif icon == "chev":
        tx += gap + icon_w
        draw_chevron_down(c, x + w - pad - 4, cy, 7, color, 1.3)
    c.text(tx, cy, label, size, color, "medium", anchor="lm")
    return x


def draw_sidebar(c: Canvas) -> None:
    c.gradient_rect(
        0,
        102,
        256,
        690,
        [(0.0, hexrgb("#131A24")), (1.0, hexrgb("#111720"))],
        radius=0,
    )
    c.line([(255.5, 102), (255.5, 792)], SIDEBAR_LINE, 1)

    def section(label: str, top: float) -> None:
        c.text(18, top + 7, label, 10, hexrgb("#7F90AA"), "bold", anchor="lm", tracking=1.45)
        c.line([(18, top + 20), (238, top + 20)], SIDEBAR_LINE, 1)

    def nav_row(y: float, label: str, count: int | None, active: bool, icon: str) -> None:
        if active:
            c.rect(12, y, 232, 30, fill=ACCENT_SOFT, radius=9)
            c.rect(16, y + 6, 3, 18, fill=ACCENT, radius=1.5)
        cy = y + 15
        icon_color = ACCENT if active else TEXT_DIM
        tx = 30
        if icon == "note":
            draw_note(c, tx, cy, 13, icon_color)
        elif icon == "menu":
            draw_menu(c, tx, cy, 12, icon_color, 1.4)
        elif icon == "clock":
            draw_clock(c, tx, cy, 13, icon_color, 1.3)
        elif icon == "star":
            draw_star(c, tx, cy, 6.5, icon_color, True)
        text_color = hexrgb("#EDF3FF") if active else hexrgb("#C8D4E6")
        c.text(50, cy, label, 13.2 if not active else 13.2, text_color, "medium" if active else "regular", anchor="lm")
        if count is not None:
            if active:
                c.rect(208, y + 6, 26, 18, fill=ACCENT_EDGE, radius=9)
                c.text(221, cy, str(count), 10.5, hexrgb("#DCE8FF"), "bold", anchor="mm")
            else:
                c.text(230, cy, str(count), 10.8, TEXT_DIM, "medium", anchor="rm")

    section("LIBRARY", 112)
    y = 142
    nav_row(y, "Now Playing", None, False, "note")
    nav_row(y + 34, "Tracks", 6, True, "menu")
    nav_row(y + 68, "Recent", 4, False, "clock")
    nav_row(y + 102, "Top Rated", 3, False, "star")

    section("BROWSE", 286)
    # Artists (expanded)
    yh = 318
    draw_chevron_down(c, 24, yh + 14, 9, TEXT_MUTED, 1.4)
    c.text(38, yh + 14, "Artists", 12.5, TEXT_SOFT, "medium", anchor="lm")
    c.text(230, yh + 14, "3", 10.8, TEXT_DIM, "medium", anchor="rm")
    artist_rows = [
        ("Aurora Field", 2, hexrgb("#6F9BFF")),
        ("Boreal Choir", 2, hexrgb("#56D68D")),
        ("Copper Kite", 2, hexrgb("#FFC157")),
    ]
    sy = yh + 28
    for i, (name, count, dot_col) in enumerate(artist_rows):
        ry = sy + i * 26
        c.ellipse(42, ry + 13, 3.2, 3.2, fill=dot_col)
        c.text(54, ry + 13, name, 12.2, TEXT_MUTED, "regular", anchor="lm")
        c.text(230, ry + 13, str(count), 10.5, TEXT_DIM, "regular", anchor="rm")
    # Albums / Genres collapsed
    for i, (name, count) in enumerate((("Albums", 3), ("Genres", 3))):
        ry = sy + 78 + i * 30
        draw_chevron_right(c, 24, ry + 14, 9, TEXT_MUTED, 1.4)
        c.text(38, ry + 14, name, 12.5, TEXT_SOFT, "medium", anchor="lm")
        c.text(230, ry + 14, str(count), 10.8, TEXT_DIM, "medium", anchor="rm")

    section("PLAYLISTS", 500)
    py = 528
    for i, (name, count, auto) in enumerate(
        (("Demo Mix", 3, False), ("Five Star Favorites", 4, False))
    ):
        ry = py + i * 32
        cy = ry + 15
        if auto:
            draw_star(c, 30, cy, 6, TEXT_DIM, True)
        else:
            draw_menu(c, 30, cy, 12, TEXT_DIM, 1.4)
        c.text(50, cy, name, 12.8, TEXT_SOFT, "regular", anchor="lm")
        c.text(230, cy, str(count), 10.8, TEXT_DIM, "medium", anchor="rm")

    section("EXTRAS", 604)
    extras = [
        ("Web Radio", "radio"),
        ("Podcasts", "podcast"),
        ("Plugins", "plugins"),
        ("Mixer / FX", "sliders"),
        ("Settings", "gear"),
    ]
    for i, (name, kind) in enumerate(extras):
        ry = 630 + i * 28
        cy = ry + 14
        if kind == "radio":
            draw_radio(c, 30, cy, 13, TEXT_DIM, 1.2)
        elif kind == "podcast":
            c.ellipse(30, cy - 1.5, 4.2, 5.2, outline=TEXT_DIM, width=1.2)
            c.line([(30, cy + 4), (30, cy + 7)], TEXT_DIM, 1.3)
            c.line([(26, cy + 7), (34, cy + 7)], TEXT_DIM, 1.3)
        elif kind == "plugins":
            for dx, dy in ((-3.2, -3.2), (3.2, -3.2), (-3.2, 3.2), (3.2, 3.2)):
                c.rect(30 + dx - 2.1, cy + dy - 2.1, 4.2, 4.2, fill=None, radius=1, outline=TEXT_DIM, width=1.1)
        elif kind == "sliders":
            draw_sliders(c, 30, cy, 13, TEXT_DIM, 1.2)
        else:
            draw_gear(c, 30, cy, 13, TEXT_DIM, SIDEBAR)
        c.text(50, cy, name, 12.6, TEXT_MUTED, "regular", anchor="lm")


def draw_header(c: Canvas) -> None:
    c.gradient_rect(0, 0, W, 102, [(0.0, HEADER_TOP), (1.0, HEADER_BOT)], radius=0)
    c.line([(0, 101.5), (W, 101.5)], SIDEBAR_LINE, 1)

    # Row 1
    c.paste_icon(22, 12, 34)
    c.text(68, 29, "SoundGiraffe", 19.5, hexrgb("#F4F7FF"), "bold", anchor="lm")

    # Search
    c.rect(390, 12, 460, 34, fill=SURFACE_INPUT, radius=17, outline=INPUT_EDGE, width=1)
    draw_search(c, 410, 29, 15, hexrgb("#8FA0B8"), 1.3)
    c.text(428, 29, "Search tracks, artists, albums…", 12.5, hexrgb("#8FA0B8"), "regular", anchor="lm")
    c.rect(790, 19, 50, 20, fill=hexrgb("#263346"), radius=6, outline=hexrgb("#36465E"), width=1)
    c.text(815, 29, "Ctrl K", 9.5, hexrgb("#9AAEC7"), "medium", anchor="mm")

    # Right controls
    c.text(1138, 29, "6 tracks · 3 artists · 3 albums", 12, TEXT_MUTED, "regular", anchor="rm")
    chevron_pill(c, 1152, 14, "Follow OS", 108)
    chevron_pill(c, 1268, 14, "Modern", 98)
    c.rect(1380, 11, 36, 36, fill=PILL_BG, radius=18, outline=PILL_EDGE, width=1)
    draw_gear(c, 1398, 29, 16, hexrgb("#C6D3E5"), PILL_BG)

    # Row 2 action pills
    x = 22
    for label, dot in (
        ("+ Add Folder", None),
        ("+ Add Files", None),
        ("New Playlist", None),
        ("USB Bundle", None),
        ("Party", hexrgb("#FFC157")),
        ("Record", hexrgb("#F27C7C")),
    ):
        x = action_pill(c, x, 57, label, dot) + 8
    # Status right
    sx = 1416
    c.text(sx, 75, "Library up to date", 11.8, TEXT_MUTED, "regular", anchor="rm")
    tw = c.text_width("Library up to date", 11.8, "regular")
    c.ellipse(sx - tw - 10, 75, 3.2, 3.2, fill=GREEN)
    # tiny sync chip
    c.text(sx - tw - 24, 75, "Synced", 10.5, hexrgb("#7E93AE"), "medium", anchor="rm")


def draw_track_table(c: Canvas) -> None:
    x0, y0, cw, ch = 280, 180, 772, 588
    c.shadow(x0, y0, cw, ch, 16, blur=18, dy=8, alpha=95)
    c.gradient_rect(
        x0,
        y0,
        cw,
        ch,
        [(0.0, hexrgb("#1F2836")), (0.45, CARD), (1.0, hexrgb("#1B2330"))],
        radius=16,
        outline=CARD_EDGE,
    )
    c.line([(x0 + 20, y0 + 1.5), (x0 + cw - 20, y0 + 1.5)], hexrgb("#32415A"), 1)

    # Card header
    c.text(300, 210, "All Tracks", 16.5, hexrgb("#F0F4FC"), "bold", anchor="lm")
    tw = c.text_width("All Tracks", 16.5, "bold")
    c.text(300 + tw + 12, 210, "6 tracks", 12, TEXT_DIM, "regular", anchor="lm")
    # right chips
    xr = small_chip(c, 1032, 198, "All genres", hexrgb("#1B2431"), hexrgb("#2B384C"), TEXT_MUTED, 24, 11, icon="chev")
    small_chip(c, xr - 8, 198, "4.0+", hexrgb("#1B2431"), hexrgb("#2B384C"), TEXT_MUTED, 24, 11, icon="star")

    # Table header
    hy = 246
    c.rect(300, hy, 732, 32, fill=hexrgb("#17202C"), radius=8)
    cols = [
        ("TITLE", 338, 0),
        ("ARTIST", 522, 0),
        ("ALBUM", 636, 0),
        ("YEAR", 762, 0),
        ("GENRE", 806, 0),
        ("TIME", 880, 0),
        ("RATING", 930, 0),
    ]
    for i, (label, cx, _) in enumerate(cols):
        color = ACCENT_LIGHT if i == 0 else hexrgb("#8A9DB8")
        c.text(cx, hy + 16, label, 10.2, color, "bold", anchor="lm", tracking=0.65)
        if i == 0:
            lw = c.text_width(label, 10.2, "bold", 0.65)
            ax = cx + lw + 6
            c.poly(
                [
                    (ax, hy + 13),
                    (ax + 7, hy + 13),
                    (ax + 3.5, hy + 19),
                ],
                fill=ACCENT_LIGHT,
            )

    tracks = [
        ("Neon Sunrise", "Aurora Field", "Glass Horizon", "2024", "Electronic", "3:32", 5),
        ("Glass Horizon", "Aurora Field", "Glass Horizon", "2024", "Electronic", "2:08", 4),
        ("Ice and Pine", "Boreal Choir", "Still Water", "2023", "Ambient", "4:18", 5),
        ("Still Water", "Boreal Choir", "Still Water", "2023", "Ambient", "3:12", 4),
        ("Paper Boat", "Copper Kite", "Sunday Window", "2025", "Folk", "2:46", 3),
        ("Sunday Window", "Copper Kite", "Sunday Window", "2025", "Folk", "3:58", 4),
    ]
    ry = 288
    for idx, (title, artist, album, year, genre, dur, rating) in enumerate(tracks):
        y = ry + idx * 68
        active = idx == 0
        if active:
            c.gradient_rect(
                300,
                y,
                732,
                64,
                [(0.0, ROW_ACTIVE_TOP), (1.0, ROW_ACTIVE_BOT)],
                radius=10,
                outline=ROW_ACTIVE_EDGE,
            )
            c.rect(305, y + 16, 3, 32, fill=hexrgb("#7BA4FF"), radius=1.5)
        else:
            fill = ROW if idx % 2 == 1 else hexrgb("#19212E")
            c.rect(300, y, 732, 64, fill=fill, radius=10, outline=ROW_EDGE, width=1)
        cy = y + 32
        # checkbox
        if active:
            c.rect(312, cy - 8, 16, 16, fill=ACCENT, radius=4, outline=hexrgb("#8FB0FF"), width=1)
            draw_check(c, 320, cy, 10, (255, 255, 255), 2.0)
        else:
            c.rect(312, cy - 8, 16, 16, fill=None, radius=4, outline=hexrgb("#3B4A62"), width=1.2)
        title_color = hexrgb("#ACC7FF") if active else hexrgb("#E7EEF9")
        c.text(338, cy, title, 13.5, title_color, "medium" if active else "regular", anchor="lm")
        c.text(522, cy, artist, 13.0, hexrgb("#C2D0E3"), "regular", anchor="lm")
        c.text(636, cy, album, 13.0, hexrgb("#B3C2D7"), "regular", anchor="lm")
        c.text(762, cy, year, 12.4, hexrgb("#8E9FB8"), "regular", anchor="lm")
        c.text(806, cy, genre, 12.4, hexrgb("#8E9FB8"), "regular", anchor="lm")
        c.text(880, cy, dur, 12.4, hexrgb("#9BACC4"), "medium", anchor="lm")
        for s in range(5):
            sx = 937 + s * 13.2
            if s < rating:
                draw_star(c, sx, cy, 5.5, STAR, True)
            else:
                draw_star(c, sx, cy, 5.5, STAR_OFF, False, 1.1)

    # footer
    c.text(300, 722, "6 tracks · 3 artists · 3 albums · 19:54 total", 11.5, TEXT_DIM, "regular", anchor="lm")
    c.text(1032, 722, "Showing 1–6 of 6", 11.5, TEXT_DIM, "regular", anchor="rm")


def draw_now_playing(c: Canvas) -> None:
    x0, y0, cw, ch = 1070, 180, 346, 588
    c.shadow(x0, y0, cw, ch, 16, blur=18, dy=8, alpha=105)
    c.gradient_rect(
        x0,
        y0,
        cw,
        ch,
        [(0.0, hexrgb("#253144")), (0.45, hexrgb("#1F2939")), (1.0, hexrgb("#1A2230"))],
        radius=16,
        outline=hexrgb("#314058"),
    )
    c.line([(x0 + 20, y0 + 1.5), (x0 + cw - 20, y0 + 1.5)], hexrgb("#3B4D69"), 1)

    # eyebrow
    c.text(1090, 210, "NOW PLAYING", 10, ACCENT_LIGHT, "bold", anchor="lm", tracking=1.55)
    c.rect(1320, 199, 76, 22, fill=hexrgb("#213A36"), radius=11, outline=hexrgb("#376A57"), width=1)
    c.ellipse(1332, 210, 3, 3, fill=GREEN)
    c.text(1341, 210, "PLAYING", 8.6, hexrgb("#A5E5C1"), "bold", anchor="lm", tracking=0.55)

    # Album art
    c.shadow(1090, 232, 306, 306, 14, blur=18, dy=8, alpha=140)
    c.paste_art(1090, 232, 306, 306, radius=14, variant=0)
    c.rect(1090, 232, 306, 306, fill=None, radius=14, outline=hexrgb("#40516C"), width=1)

    # Track identity
    c.text(1090, 558, "Neon Sunrise", 23, hexrgb("#F5F8FF"), "bold", anchor="lm")
    c.text(1090, 587, "Aurora Field", 14.2, hexrgb("#C7D5E8"), "medium", anchor="lm")
    c.text(1090, 609, "Glass Horizon · 2024 · Electronic", 12, TEXT_MUTED, "regular", anchor="lm")

    # rating + format
    for i in range(5):
        draw_star(c, 1097 + i * 15.5, 632, 6, STAR, True)
    c.text(1186, 632, "5.0", 11.5, hexrgb("#B7C6DC"), "medium", anchor="lm")
    small_chip(c, 1396, 621, "FLAC 24-bit", ACCENT_SOFT, ACCENT_EDGE, ACCENT_LIGHT, 22, 10.0)

    # progress
    track_x, track_w = 1090, 306
    track_y = 664
    c.rect(track_x, track_y - 2.5, track_w, 5, fill=hexrgb("#2C3A50"), radius=2.5)
    done = track_w * (32.0 / 212.0)
    c.gradient_rect(
        track_x,
        track_y - 2.5,
        done,
        5,
        [(0.0, hexrgb("#7EA6FF")), (1.0, ACCENT)],
        radius=2.5,
        outline=None,
        vertical=False,
    )
    cx = track_x + done
    c.ellipse(cx, track_y, 6.5, 6.5, fill=hexrgb("#E9F0FF"))
    c.ellipse(cx, track_y, 4.5, 4.5, fill=ACCENT)
    c.text(1090, 685, "0:32", 11.5, ACCENT_LIGHT, "medium", anchor="lm")
    c.text(1396, 685, "3:32", 11.5, TEXT_MUTED, "regular", anchor="rm")

    # transport
    cy = 724
    draw_shuffle(c, 1146, cy, 16, hexrgb("#A9B9CF"), 1.4)
    draw_prev(c, 1194, cy, 17, hexrgb("#E2EAF7"))
    c.shadow(1221, cy - 22, 44, 44, 22, blur=14, dy=4, alpha=110, color=(38, 76, 190))
    c.gradient_rect(1221, cy - 22, 44, 44, [(0.0, hexrgb("#7DA5FF")), (1.0, ACCENT)], radius=22)
    c.rect(1221, cy - 22, 44, 44, fill=None, radius=22, outline=hexrgb("#A3BEFF"), width=1)
    draw_pause(c, 1243, cy, 15, (255, 255, 255))
    draw_next(c, 1292, cy, 17, hexrgb("#E2EAF7"))
    draw_repeat(c, 1340, cy, 16, ACCENT_LIGHT, 1.4)


def draw_bottom_bar(c: Canvas) -> None:
    c.gradient_rect(0, 792, W, 108, [(0.0, hexrgb("#151D28")), (1.0, hexrgb("#111721"))], radius=0)
    c.line([(0, 792.5), (W, 792.5)], hexrgb("#29374C"), 1)
    c.line([(0, 793.5), (W, 793.5)], hexrgb("#1B2534"), 1)

    # left track
    c.paste_art(24, 814, 64, 64, radius=10, variant=0)
    c.rect(24, 814, 64, 64, fill=None, radius=10, outline=hexrgb("#3A4A62"), width=1)
    c.text(104, 836, "Neon Sunrise", 15.5, hexrgb("#F2F6FD"), "medium", anchor="lm")
    c.text(104, 860, "Aurora Field — Glass Horizon", 12, TEXT_MUTED, "regular", anchor="lm")

    # centre transport
    cx_group = 780
    cy = 830
    draw_shuffle(c, cx_group - 106, cy, 16, TEXT_MUTED, 1.4)
    draw_prev(c, cx_group - 58, cy, 17, hexrgb("#D8E2F1"))
    c.shadow(cx_group - 21, cy - 21, 42, 42, 21, blur=12, dy=4, alpha=90, color=(38, 76, 190))
    c.gradient_rect(cx_group - 21, cy - 21, 42, 42, [(0.0, hexrgb("#7DA5FF")), (1.0, ACCENT)], radius=21)
    c.rect(cx_group - 21, cy - 21, 42, 42, fill=None, radius=21, outline=hexrgb("#A3BEFF"), width=1)
    draw_pause(c, cx_group, cy, 14, (255, 255, 255))
    draw_next(c, cx_group + 58, cy, 17, hexrgb("#D8E2F1"))
    draw_repeat(c, cx_group + 106, cy, 16, ACCENT_LIGHT, 1.4)

    # progress
    px0, pw = 600, 360
    py = 872
    c.rect(px0, py - 3, pw, 6, fill=hexrgb("#2B394E"), radius=3)
    done = pw * (32.0 / 212.0)
    c.gradient_rect(px0, py - 3, done, 6, [(0.0, hexrgb("#7EA6FF")), (1.0, ACCENT)], radius=3, vertical=False)
    c.ellipse(px0 + done, py, 6, 6, fill=hexrgb("#ECF2FF"))
    c.ellipse(px0 + done, py, 4, 4, fill=ACCENT)
    c.text(px0 - 14, py, "0:32", 11.5, hexrgb("#B9C9E0"), "medium", anchor="rm")
    c.text(px0 + pw + 14, py, "3:32", 11.5, TEXT_MUTED, "regular", anchor="lm")

    # right controls
    draw_volume(c, 1146, 828, 16, hexrgb("#A9B9CF"), True)
    vx, vw = 1170, 160
    c.rect(vx, 825, vw, 6, fill=hexrgb("#2B394E"), radius=3)
    c.gradient_rect(vx, 825, vw * 0.72, 6, [(0.0, hexrgb("#7EA6FF")), (1.0, ACCENT)], radius=3, vertical=False)
    c.ellipse(vx + vw * 0.72, 828, 6, 6, fill=hexrgb("#E9F0FF"))
    c.ellipse(vx + vw * 0.72, 828, 4, 4, fill=ACCENT)

    # EQ / VIS toggles right aligned
    def toggle(right: float, label: str, active: bool) -> float:
        tw = c.text_width(label, 11.5, "bold")
        w = 24 + tw
        x = right - w
        if active:
            c.rect(x, 852, w, 28, fill=ACCENT_SOFT, radius=14, outline=ACCENT_EDGE, width=1)
            col = ACCENT_LIGHT
        else:
            c.rect(x, 852, w, 28, fill=hexrgb("#1B2431"), radius=14, outline=hexrgb("#2B384C"), width=1)
            col = TEXT_MUTED
        c.text(x + w / 2, 866, label, 11.5, col, "bold", anchor="mm")
        return x

    eq_x = toggle(1352, "EQ", True)
    toggle(1416, "VIS", False)
    draw_sliders(c, eq_x - 28, 866, 13, TEXT_MUTED, 1.2)


def main() -> None:
    c = Canvas(W, H, SS, BG)
    draw_header(c)
    draw_sidebar(c)
    # main panel title/actions
    c.text(280, 129, "Tracks", 27, hexrgb("#F3F6FD"), "bold", anchor="lm")
    c.text(281, 155, "6 tracks · 3 artists · 3 albums", 12.5, TEXT_MUTED, "regular", anchor="lm")
    # search input
    c.rect(944, 126, 256, 34, fill=SURFACE_INPUT, radius=17, outline=INPUT_EDGE, width=1)
    draw_search(c, 964, 143, 15, hexrgb("#8FA0B8"), 1.3)
    c.text(982, 143, "Search library…", 12.5, hexrgb("#8FA0B8"), "regular", anchor="lm")
    # play selection button
    c.shadow(1212, 126, 204, 34, 17, blur=10, dy=3, alpha=85, color=(33, 70, 180))
    c.gradient_rect(
        1212,
        126,
        204,
        34,
        [(0.0, hexrgb("#72A0FF")), (1.0, ACCENT)],
        radius=17,
        outline=hexrgb("#8FB0FF"),
    )
    draw_play(c, 1234, 143, 11, (255, 255, 255))
    c.text(1248, 143, "Play Selection", 13, (255, 255, 255), "bold", anchor="lm")

    draw_track_table(c)
    draw_now_playing(c)
    draw_bottom_bar(c)
    c.finish(OUT, BG)


if __name__ == "__main__":
    main()
