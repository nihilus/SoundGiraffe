#!/usr/bin/env python3
"""Shared Pillow helpers for the README UI preview renderers.

The previews are illustrative renders (not live captures) drawn at a
supersampled resolution and downsampled with Lanczos filtering.
"""

from __future__ import annotations

import math
import random
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ICON_PATH = ROOT / "docs" / "icon.png"

ROBOTO_DIR = Path("/usr/share/fonts/truetype/roboto/unhinted/RobotoTTF")
FONT_FILES = {
    "regular": ROBOTO_DIR / "Roboto-Regular.ttf",
    "medium": ROBOTO_DIR / "Roboto-Medium.ttf",
    "bold": ROBOTO_DIR / "Roboto-Bold.ttf",
    "light": ROBOTO_DIR / "Roboto-Light.ttf",
    "mono": Path("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
    "mono_bold": Path("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf"),
    "sans": Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
    "sans_bold": Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
}

_FONTS: dict[tuple[str, int], ImageFont.FreeTypeFont] = {}
_ICON_CACHE: dict[int, Image.Image] = {}


def hexrgb(value: str) -> tuple[int, int, int]:
    value = value.lstrip("#")
    return (int(value[0:2], 16), int(value[2:4], 16), int(value[4:6], 16))


def mix(
    a: tuple[int, int, int],
    b: tuple[int, int, int],
    t: float,
) -> tuple[int, int, int]:
    return tuple(int(round(a[i] * (1.0 - t) + b[i] * t)) for i in range(3))


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def load_font(weight: str, size_px: int) -> ImageFont.FreeTypeFont:
    key = (weight, size_px)
    if key not in _FONTS:
        path = FONT_FILES[weight]
        _FONTS[key] = ImageFont.truetype(str(path), max(1, size_px))
    return _FONTS[key]


def icon_image(size_px: int) -> Image.Image:
    if size_px not in _ICON_CACHE:
        icon = Image.open(ICON_PATH).convert("RGBA")
        _ICON_CACHE[size_px] = icon.resize((size_px, size_px), Image.Resampling.LANCZOS)
    return _ICON_CACHE[size_px]


def album_art(width: float, height: float, ss: int, variant: int = 0) -> Image.Image:
    """Procedural album artwork used as the embedded art placeholder."""
    W = max(4, int(round(width * ss)))
    H = max(4, int(round(height * ss)))
    palettes = [
        # Neon Sunrise (Glass Horizon)
        {
            "sky": ["#0B1030", "#1B1B54", "#46266A", "#9B3F6E", "#E87463"],
            "sun": ["#FFE59D", "#FF8A63"],
            "hill": ["#181134", "#100B25"],
            "water": "#0B0A22",
            "reflect": "#F59A73",
        },
        # Still Water (Boreal Choir)
        {
            "sky": ["#061722", "#0B2C39", "#124955", "#1F6D72", "#79C7BC"],
            "sun": ["#F4FFF9", "#8BE2D0"],
            "hill": ["#0A1B24", "#061118"],
            "water": "#061018",
            "reflect": "#9BE5D6",
        },
        # Sunday Window (Copper Kite)
        {
            "sky": ["#261710", "#4F2F1D", "#8B5330", "#C88248", "#F0BE7A"],
            "sun": ["#FFF5CF", "#FFB45E"],
            "hill": ["#2A1B13", "#1A100B"],
            "water": "#1D120C",
            "reflect": "#FFD18B",
        },
    ]
    pal = palettes[variant % len(palettes)]
    stops = [hexrgb(c) for c in pal["sky"]]
    t = np.linspace(0.0, 1.0, H)
    pos = np.linspace(0.0, 1.0, len(stops))
    cols = np.zeros((H, 3))
    for ch in range(3):
        vals = [c[ch] for c in stops]
        cols[:, ch] = np.interp(t, pos, vals)
    arr = np.zeros((H, W, 4), dtype=np.uint8)
    arr[:, :, :3] = np.clip(cols.round(), 0, 255).astype(np.uint8)[:, None, :]
    arr[:, :, 3] = 255
    im = Image.fromarray(arr, "RGBA")

    rng = random.Random(1701 + variant * 97)
    overlay = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    od = ImageDraw.Draw(overlay)
    for _ in range(44):
        sx = rng.uniform(0.04, 0.96) * W
        sy = rng.uniform(0.04, 0.50) * H
        sr = rng.uniform(0.0025, 0.006) * W
        sa = rng.randint(40, 130)
        od.ellipse([sx - sr, sy - sr, sx + sr, sy + sr], fill=(255, 255, 255, sa))
    im = Image.alpha_composite(im, overlay)

    # Sun with retro stepped lower half.
    cx = W * 0.5
    cy = H * 0.47
    rad = W * 0.235
    sun_mask = Image.new("L", (W, H), 0)
    sd = ImageDraw.Draw(sun_mask)
    sd.ellipse([cx - rad, cy - rad * 0.98, cx + rad, cy + rad * 0.98], fill=255)
    for frac in (0.18, 0.38, 0.56):
        y0 = cy + rad * frac
        band = max(2, int(round(H * 0.022)))
        sd.rectangle([cx - rad * 1.2, y0, cx + rad * 1.2, y0 + band], fill=0)
    sun_top = hexrgb(pal["sun"][0])
    sun_bot = hexrgb(pal["sun"][1])
    sy0, sy1 = cy - rad, cy + rad
    sun_arr = np.zeros((H, W, 4), dtype=np.uint8)
    for y in range(max(0, int(sy0)), min(H, int(sy1) + 1)):
        f = (y - sy0) / max(1.0, sy1 - sy0)
        col = mix(sun_top, sun_bot, max(0.0, min(1.0, f)))
        sun_arr[y, :, 0] = col[0]
        sun_arr[y, :, 1] = col[1]
        sun_arr[y, :, 2] = col[2]
        sun_arr[y, :, 3] = 255
    sun_layer = Image.fromarray(sun_arr, "RGBA")
    sun_layer.putalpha(sun_mask)
    im = Image.alpha_composite(im, sun_layer)

    draw = ImageDraw.Draw(im)
    # Soft hills / horizon silhouettes.
    back = hexrgb(pal["hill"][0])
    front = hexrgb(pal["hill"][1])
    horizon = H * 0.68
    pts1 = [(0, H)]
    for i in range(41):
        xf = i / 40.0
        y = horizon + math.sin(xf * 7.0 + 0.8 + variant) * H * 0.030
        y += math.sin(xf * 17.0 + variant * 2.1) * H * 0.012
        pts1.append((xf * W, y))
    pts1.append((W, H))
    draw.polygon(pts1, fill=back)
    horizon2 = H * 0.78
    pts2 = [(0, H)]
    for i in range(31):
        xf = i / 30.0
        y = horizon2 + math.sin(xf * 5.3 + 2.0 + variant * 1.4) * H * 0.025
        pts2.append((xf * W, y))
    pts2.append((W, H))
    draw.polygon(pts2, fill=front)
    # Water / foreground band with reflection lines.
    water = hexrgb(pal["water"])
    draw.rectangle([0, int(H * 0.84), W, H], fill=water)
    reflect = hexrgb(pal["reflect"])
    for i, yf in enumerate((0.87, 0.905, 0.935, 0.96)):
        half = W * (0.20 - i * 0.035)
        y = H * yf
        col = mix(water, reflect, 0.55 - i * 0.10)
        draw.rounded_rectangle(
            [cx - half, y - H * 0.008, cx + half, y + H * 0.008],
            radius=max(1, int(H * 0.008)),
            fill=col,
        )
    # Subtle dark vignette border for depth.
    border = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    bd = ImageDraw.Draw(border)
    bd.rectangle([0, 0, W - 1, H - 1], outline=(0, 0, 0, 70), width=max(1, int(round(ss * 1.2))))
    im = Image.alpha_composite(im, border)
    return im


class Canvas:
    def __init__(
        self,
        width: int,
        height: int,
        ss: int = 2,
        bg: tuple[int, int, int] = (0, 0, 0),
    ) -> None:
        self.w = width
        self.h = height
        self.ss = ss
        self.W = int(round(width * ss))
        self.H = int(round(height * ss))
        fill = bg + (255,) if len(bg) == 3 else bg
        self.img = Image.new("RGBA", (self.W, self.H), fill)
        self.draw = ImageDraw.Draw(self.img)

    # -- coordinate helpers -------------------------------------------------
    def _s(self, v: float) -> int:
        return int(round(v * self.ss))

    def _box(self, x: float, y: float, w: float, h: float) -> tuple[int, int, int, int]:
        x0 = self._s(x)
        y0 = self._s(y)
        x1 = self._s(x + w) - 1
        y1 = self._s(y + h) - 1
        return (x0, y0, x1, y1)

    # -- primitives ---------------------------------------------------------
    def rect(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        fill: tuple[int, int, int] | None = None,
        radius: float = 0,
        outline: tuple[int, int, int] | None = None,
        width: float = 1.0,
    ) -> None:
        box = self._box(x, y, w, h)
        ow = max(1, self._s(width)) if outline is not None else 0
        if radius <= 0:
            self.draw.rectangle(box, fill=fill, outline=outline, width=ow)
        else:
            self.draw.rounded_rectangle(
                box,
                radius=self._s(radius),
                fill=fill,
                outline=outline,
                width=ow,
            )

    def ellipse(
        self,
        cx: float,
        cy: float,
        rx: float,
        ry: float,
        fill: tuple[int, int, int] | None = None,
        outline: tuple[int, int, int] | None = None,
        width: float = 1.0,
    ) -> None:
        box = (
            self._s(cx - rx),
            self._s(cy - ry),
            self._s(cx + rx) - 1,
            self._s(cy + ry) - 1,
        )
        ow = max(1, self._s(width)) if outline is not None else 0
        self.draw.ellipse(box, fill=fill, outline=outline, width=ow)

    def line(
        self,
        points: list[tuple[float, float]],
        fill: tuple[int, int, int],
        width: float = 1.0,
        joint: str | None = "curve",
    ) -> None:
        pts = [(self._s(x), self._s(y)) for x, y in points]
        ow = max(1, self._s(width))
        if len(pts) > 2 and joint:
            self.draw.line(pts, fill=fill, width=ow, joint=joint)
        else:
            self.draw.line(pts, fill=fill, width=ow)
        # Round the ends for a cleaner look on thick strokes.
        if ow >= 4:
            r = ow / 2.0
            for px, py in (pts[0], pts[-1]):
                self.draw.ellipse([px - r, py - r, px + r, py + r], fill=fill)

    def poly(
        self,
        points: list[tuple[float, float]],
        fill: tuple[int, int, int] | None = None,
        outline: tuple[int, int, int] | None = None,
        width: float = 1.0,
    ) -> None:
        pts = [(self._s(x), self._s(y)) for x, y in points]
        if fill is not None:
            self.draw.polygon(pts, fill=fill)
        if outline is not None:
            ow = max(1, self._s(width))
            self.draw.line(pts + [pts[0]], fill=outline, width=ow, joint="curve")

    def arc(
        self,
        cx: float,
        cy: float,
        rx: float,
        ry: float,
        start: float,
        end: float,
        fill: tuple[int, int, int],
        width: float = 1.0,
    ) -> None:
        box = (
            self._s(cx - rx),
            self._s(cy - ry),
            self._s(cx + rx) - 1,
            self._s(cy + ry) - 1,
        )
        self.draw.arc(box, start, end, fill=fill, width=max(1, self._s(width)))

    # -- gradients, shadows, layers ----------------------------------------
    def gradient_rect(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        stops: list[tuple[float, tuple[int, int, int]]],
        radius: float = 0,
        vertical: bool = True,
        outline: tuple[int, int, int] | None = None,
        outline_width: float = 1.0,
    ) -> None:
        bw = max(1, self._s(w))
        bh = max(1, self._s(h))
        if vertical:
            t = np.linspace(0.0, 1.0, bh)
            grad = np.zeros((bh, bw, 3))
            pos = [p for p, _ in stops]
            for ch in range(3):
                vals = [c[ch] for _, c in stops]
                grad[:, :, ch] = np.interp(t, pos, vals)[:, None]
        else:
            t = np.linspace(0.0, 1.0, bw)
            grad = np.zeros((bh, bw, 3))
            pos = [p for p, _ in stops]
            for ch in range(3):
                vals = [c[ch] for _, c in stops]
                grad[:, :, ch] = np.interp(t, pos, vals)[None, :]
        arr = np.zeros((bh, bw, 4), dtype=np.uint8)
        arr[:, :, :3] = np.clip(grad.round(), 0, 255).astype(np.uint8)
        arr[:, :, 3] = 255
        layer = Image.fromarray(arr, "RGBA")
        if radius > 0:
            mask = Image.new("L", (bw, bh), 0)
            ImageDraw.Draw(mask).rounded_rectangle(
                [0, 0, bw - 1, bh - 1], radius=self._s(radius), fill=255
            )
            layer.putalpha(mask)
        self.img.alpha_composite(layer, (self._s(x), self._s(y)))
        if outline is not None:
            self.rect(x, y, w, h, fill=None, radius=radius, outline=outline, width=outline_width)

    def shadow(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        radius: float,
        blur: float = 12.0,
        dy: float = 4.0,
        alpha: int = 90,
        color: tuple[int, int, int] = (0, 0, 0),
    ) -> None:
        pad = blur * 3.0 + abs(dy) + 2.0
        cx0 = max(0, int((x - pad) * self.ss))
        cy0 = max(0, int((y + dy - pad) * self.ss))
        cx1 = min(self.W, int((x + w + pad) * self.ss))
        cy1 = min(self.H, int((y + h + dy + pad) * self.ss))
        if cx1 <= cx0 or cy1 <= cy0:
            return
        local = Image.new("RGBA", (cx1 - cx0, cy1 - cy0), (0, 0, 0, 0))
        ld = ImageDraw.Draw(local)
        bx0 = int(round(x * self.ss)) - cx0
        by0 = int(round((y + dy) * self.ss)) - cy0
        bx1 = int(round((x + w) * self.ss)) - cx0 - 1
        by1 = int(round((y + h + dy) * self.ss)) - cy0 - 1
        ld.rounded_rectangle(
            [bx0, by0, bx1, by1],
            radius=self._s(radius),
            fill=color + (alpha,),
        )
        local = local.filter(ImageFilter.GaussianBlur(blur * self.ss))
        self.img.alpha_composite(local, (cx0, cy0))

    def composite(self, layer: Image.Image, x: float, y: float, radius: float = 0.0) -> None:
        if radius > 0:
            mask = Image.new("L", layer.size, 0)
            ImageDraw.Draw(mask).rounded_rectangle(
                [0, 0, layer.width - 1, layer.height - 1],
                radius=self._s(radius),
                fill=255,
            )
            layer = layer.copy()
            a = layer.getchannel("A")
            # multiply alpha by mask
            from PIL import ImageChops

            layer.putalpha(ImageChops.multiply(a, mask))
        self.img.alpha_composite(layer, (self._s(x), self._s(y)))

    def paste_icon(self, x: float, y: float, size: float) -> None:
        px = max(1, self._s(size))
        ic = icon_image(px)
        self.img.alpha_composite(ic, (self._s(x), self._s(y)))

    def paste_art(
        self,
        x: float,
        y: float,
        w: float,
        h: float,
        radius: float = 0.0,
        variant: int = 0,
    ) -> None:
        art = album_art(w, h, self.ss, variant)
        self.composite(art, x, y, radius=radius)

    # -- text ---------------------------------------------------------------
    def font(self, weight: str, size: float) -> ImageFont.FreeTypeFont:
        return load_font(weight, max(1, int(round(size * self.ss))))

    def text_width(
        self,
        s: str,
        size: float,
        weight: str = "regular",
        tracking: float = 0.0,
    ) -> float:
        f = self.font(weight, size)
        if tracking:
            return (
                sum(f.getlength(ch) for ch in s) + tracking * self.ss * max(0, len(s) - 1)
            ) / self.ss
        return f.getlength(s) / self.ss

    def text(
        self,
        x: float,
        y: float,
        s: str,
        size: float,
        color: tuple[int, int, int],
        weight: str = "regular",
        anchor: str = "lm",
        tracking: float = 0.0,
    ) -> None:
        if not s:
            return
        f = self.font(weight, size)
        if not tracking:
            self.draw.text((self._s(x), self._s(y)), s, font=f, fill=color, anchor=anchor)
            return
        widths = [f.getlength(ch) for ch in s]
        total = sum(widths) + tracking * self.ss * max(0, len(s) - 1)
        x0 = x * self.ss
        if anchor[0] == "m":
            x0 -= total / 2.0
        elif anchor[0] == "r":
            x0 -= total
        y0 = y * self.ss
        va = anchor[1] if len(anchor) > 1 else "m"
        for ch, cw in zip(s, widths):
            if ch != " ":
                self.draw.text((x0, y0), ch, font=f, fill=color, anchor="l" + va)
            x0 += cw + tracking * self.ss

    def finish(self, path: Path, background: tuple[int, int, int] = (0, 0, 0)) -> None:
        rgb = Image.new("RGB", (self.W, self.H), background)
        rgb.paste(self.img, mask=self.img.getchannel("A"))
        out = rgb.resize((self.w, self.h), Image.Resampling.LANCZOS)
        path.parent.mkdir(parents=True, exist_ok=True)
        out.save(path, "PNG", optimize=True)
        print(f"saved {path} ({out.width}x{out.height})")


# -- vector icons -----------------------------------------------------------

def draw_play(c: Canvas, cx: float, cy: float, s: float, color, flip: bool = False) -> None:
    pts = [
        (cx - s * 0.36, cy - s * 0.48),
        (cx - s * 0.36, cy + s * 0.48),
        (cx + s * 0.52, cy),
    ]
    if flip:
        pts = [(2 * cx - x, y) for x, y in pts]
    c.poly(pts, fill=color)


def draw_pause(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    bw = s * 0.27
    bh = s * 0.92
    c.rect(cx - s * 0.40, cy - bh / 2, bw, bh, fill=color, radius=s * 0.06)
    c.rect(cx + s * 0.13, cy - bh / 2, bw, bh, fill=color, radius=s * 0.06)


def draw_stop(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    d = s * 0.72
    c.rect(cx - d / 2, cy - d / 2, d, d, fill=color, radius=s * 0.08)


def draw_prev(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    bh = s * 0.86
    bw = bh * 0.74
    c.rect(cx - s * 0.52, cy - bh / 2, s * 0.17, bh, fill=color, radius=s * 0.05)
    c.poly(
        [
            (cx + s * 0.44, cy - bh / 2),
            (cx + s * 0.44, cy + bh / 2),
            (cx - s * 0.26, cy),
        ],
        fill=color,
    )


def draw_next(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    bh = s * 0.86
    c.rect(cx + s * 0.35, cy - bh / 2, s * 0.17, bh, fill=color, radius=s * 0.05)
    c.poly(
        [
            (cx - s * 0.44, cy - bh / 2),
            (cx - s * 0.44, cy + bh / 2),
            (cx + s * 0.26, cy),
        ],
        fill=color,
    )


def draw_shuffle(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    lw = max(1.0, s * 0.12)
    # two crossing arrows
    c.line([(cx - s * 0.48, cy - s * 0.30), (cx + s * 0.34, cy + s * 0.30)], color, lw)
    c.poly(
        [
            (cx + s * 0.48, cy + s * 0.37),
            (cx + s * 0.18, cy + s * 0.32),
            (cx + s * 0.38, cy + s * 0.10),
        ],
        fill=color,
    )
    c.line([(cx - s * 0.48, cy + s * 0.30), (cx + s * 0.34, cy - s * 0.30)], color, lw)
    c.poly(
        [
            (cx + s * 0.48, cy - s * 0.37),
            (cx + s * 0.38, cy - s * 0.10),
            (cx + s * 0.18, cy - s * 0.32),
        ],
        fill=color,
    )


def draw_repeat(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    lw = max(1.0, s * 0.12)
    r = s * 0.40
    c.arc(cx, cy, r, r, 200, 340, color, lw)
    c.poly(
        [
            (cx + r * 0.94, cy - r * 0.38),
            (cx + r * 0.54, cy - r * 0.52),
            (cx + r * 0.84, cy - r * 0.88),
        ],
        fill=color,
    )
    c.arc(cx, cy, r, r, 20, 160, color, lw)
    c.poly(
        [
            (cx - r * 0.94, cy + r * 0.38),
            (cx - r * 0.54, cy + r * 0.52),
            (cx - r * 0.84, cy + r * 0.88),
        ],
        fill=color,
    )


def draw_search(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    lw = max(1.0, s * 0.14)
    c.ellipse(cx - s * 0.10, cy - s * 0.10, s * 0.32, s * 0.32, outline=color, width=lw)
    c.line([(cx + s * 0.15, cy + s * 0.15), (cx + s * 0.44, cy + s * 0.44)], color, lw)


def draw_gear(
    c: Canvas,
    cx: float,
    cy: float,
    s: float,
    color,
    hole_color,
) -> None:
    outer = s * 0.47
    inner = s * 0.22
    for i in range(8):
        ang = i * math.pi / 4.0
        x0 = cx + math.cos(ang) * outer * 0.72
        y0 = cy + math.sin(ang) * outer * 0.72
        x1 = cx + math.cos(ang) * outer * 0.98
        y1 = cy + math.sin(ang) * outer * 0.98
        c.line([(x0, y0), (x1, y1)], color, width=max(1.2, s * 0.16))
    c.ellipse(cx, cy, outer * 0.76, outer * 0.76, fill=color)
    c.ellipse(cx, cy, inner, inner, fill=hole_color)


def draw_volume(c: Canvas, cx: float, cy: float, s: float, color, waves: bool = True) -> None:
    c.poly(
        [
            (cx - s * 0.48, cy - s * 0.17),
            (cx - s * 0.28, cy - s * 0.17),
            (cx - s * 0.04, cy - s * 0.40),
            (cx - s * 0.04, cy + s * 0.40),
            (cx - s * 0.28, cy + s * 0.17),
            (cx - s * 0.48, cy + s * 0.17),
        ],
        fill=color,
    )
    if waves:
        c.arc(cx - s * 0.05, cy, s * 0.28, s * 0.28, -42, 42, color, max(1.0, s * 0.11))
        c.arc(cx - s * 0.05, cy, s * 0.48, s * 0.48, -42, 42, color, max(1.0, s * 0.11))


def draw_heart(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    r = s * 0.27
    c.ellipse(cx - s * 0.21, cy - s * 0.12, r, r, fill=color)
    c.ellipse(cx + s * 0.21, cy - s * 0.12, r, r, fill=color)
    c.poly(
        [
            (cx - s * 0.47, cy - s * 0.02),
            (cx + s * 0.47, cy - s * 0.02),
            (cx, cy + s * 0.48),
        ],
        fill=color,
    )


def draw_note(c: Canvas, cx: float, cy: float, s: float, color) -> None:
    stem_x = cx + s * 0.14
    c.line([(stem_x, cy - s * 0.42), (stem_x, cy + s * 0.22)], color, max(1.4, s * 0.16))
    c.poly(
        [
            (stem_x, cy - s * 0.44),
            (stem_x + s * 0.42, cy - s * 0.26),
            (stem_x + s * 0.42, cy - s * 0.02),
            (stem_x, cy - s * 0.20),
        ],
        fill=color,
    )
    c.ellipse(cx - s * 0.12, cy + s * 0.32, s * 0.27, s * 0.20, fill=color)


def draw_star(
    c: Canvas,
    cx: float,
    cy: float,
    r: float,
    color,
    filled: bool = True,
    outline_width: float = 1.0,
) -> None:
    pts = []
    for i in range(10):
        ang = -math.pi / 2 + i * math.pi / 5.0
        rr = r if i % 2 == 0 else r * 0.44
        pts.append((cx + math.cos(ang) * rr, cy + math.sin(ang) * rr))
    if filled:
        c.poly(pts, fill=color)
    else:
        c.line(pts + [pts[0]], fill=color, width=outline_width, joint=None)


def draw_check(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.8) -> None:
    c.line(
        [
            (cx - s * 0.34, cy + s * 0.02),
            (cx - s * 0.08, cy + s * 0.28),
            (cx + s * 0.38, cy - s * 0.28),
        ],
        fill=color,
        width=width,
    )


def draw_chevron_down(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    c.line(
        [(cx - s * 0.42, cy - s * 0.18), (cx, cy + s * 0.22), (cx + s * 0.42, cy - s * 0.18)],
        fill=color,
        width=width,
    )


def draw_chevron_right(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    c.line(
        [(cx - s * 0.18, cy - s * 0.42), (cx + s * 0.22, cy), (cx - s * 0.18, cy + s * 0.42)],
        fill=color,
        width=width,
    )


def draw_menu(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.4) -> None:
    for dy in (-0.30, 0.0, 0.30):
        c.line(
            [(cx - s * 0.42, cy + s * dy), (cx + s * 0.42, cy + s * dy)],
            fill=color,
            width=width,
        )


def draw_clock(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.3) -> None:
    c.ellipse(cx, cy, s * 0.42, s * 0.42, outline=color, width=width)
    c.line([(cx, cy - s * 0.23), (cx, cy), (cx + s * 0.18, cy + s * 0.12)], color, width)


def draw_sliders(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.3) -> None:
    for dx, knob in ((-0.28, -0.10), (0.02, 0.14), (0.30, -0.04)):
        x = cx + s * dx
        c.line([(x, cy - s * 0.40), (x, cy + s * 0.40)], color, width)
        c.ellipse(x, cy + s * knob, s * 0.09, s * 0.09, fill=color)


def draw_radio(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.3) -> None:
    c.rect(cx - s * 0.42, cy - s * 0.18, s * 0.84, s * 0.54, fill=None, radius=s * 0.10, outline=color, width=width)
    c.ellipse(cx - s * 0.16, cy + s * 0.10, s * 0.16, s * 0.16, outline=color, width=width)
    c.line([(cx + s * 0.16, cy + s * 0.18), (cx + s * 0.32, cy + s * 0.18)], color, width)
    c.line([(cx - s * 0.20, cy - s * 0.18), (cx + s * 0.18, cy - s * 0.46)], color, width)


def draw_wifi(c: Canvas, cx: float, cy: float, s: float, color, width: float = 1.3) -> None:
    for r in (0.50, 0.34, 0.18):
        rr = s * r
        c.arc(cx, cy + s * 0.34, rr, rr, 225, 315, color, width)
    c.ellipse(cx, cy + s * 0.36, s * 0.05, s * 0.05, fill=color)


def draw_battery(c: Canvas, x: float, y: float, w: float, h: float, color, fill_frac: float) -> None:
    c.rect(x, y, w, h, fill=None, radius=h * 0.25, outline=color, width=1.2)
    c.rect(x + w + 1.0, y + h * 0.28, 2.2, h * 0.44, fill=color, radius=1.0)
    pad = 2.0
    fw = max(1.0, (w - pad * 2) * fill_frac)
    c.rect(x + pad, y + pad, fw, h - pad * 2, fill=color, radius=max(0.5, h * 0.12))


def draw_signal(c: Canvas, x: float, y: float, color) -> None:
    for i, hgt in enumerate((3.5, 6.0, 8.5, 11.0)):
        c.rect(x + i * 3.6, y - hgt, 2.4, hgt, fill=color, radius=0.8)
