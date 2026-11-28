"""Dossier icon concepts: pixel art with a Bayer 8x8 ordered dither, in the
macOS icon shape. Pure numpy + zlib (no imaging library on this Mac)."""
import struct, sys, zlib
import numpy as np

OUT = sys.argv[1] if len(sys.argv) > 1 else "."
G = 52            # pixel-art grid of the icon body
S = 16            # each art pixel -> 16x16 px; body = 832 px
CANVAS = 1024
OFF = (CANVAS - G * S) // 2

BAYER = np.array([
    [0, 32, 8, 40, 2, 34, 10, 42], [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38], [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41], [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37], [63, 31, 55, 23, 61, 29, 53, 21]]) / 64.0


def hexrgb(h):
    h = h.lstrip("#")
    return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], dtype=float)


INK = hexrgb("#0b0f17")      # app background, dark
NIGHT = hexrgb("#111a2e")
DEEP = hexrgb("#1c2b4f")
BLUE = hexrgb("#3b82f6")     # Berth blue accent
SKY = hexrgb("#60a5fa")
AMBER = hexrgb("#f5b942")    # needs-you amber
WHITE = hexrgb("#e8edf5")
GREY = hexrgb("#2a3346")
ROCK = hexrgb("#1a2130")


def dither(t, a, b):
    """Two-colour ordered dither: t in [0,1] per pixel picks b over a."""
    yy, xx = np.mgrid[0:G, 0:G]
    th = BAYER[yy % 8, xx % 8]
    pick = (t > th)[..., None]
    return np.where(pick, b, a)


def blank(c):
    return np.broadcast_to(c, (G, G, 3)).copy()


def concept_lighthouse():
    yy, xx = np.mgrid[0:G, 0:G].astype(float)
    img = dither(np.clip((yy - 4) / (G * 0.62), 0, 1), DEEP, INK)        # sky, lighter at the top
    rng = np.random.default_rng(11)
    for _ in range(12):
        x, y = rng.integers(3, G - 3), rng.integers(3, 22)
        img[y, x] = WHITE * (0.55 + 0.45 * rng.random())
    lx, ly = 34, 18                                                      # lamp
    # twin beams, dithered amber fading with distance
    ang = np.arctan2(ly - yy, lx - xx)
    dist = np.hypot(xx - lx, yy - ly)
    left = (np.abs(ang - 0.30) < 0.17) & (xx < lx - 1)
    right = (np.abs(ang - (np.pi - 0.30)) < 0.12) & (xx > lx + 1)
    t = np.clip(1.05 - dist / 30.0, 0, 1)
    img = np.where((left | right)[..., None], dither(t * 0.9, img, AMBER), img)
    # sea with a dithered amber glint under the beam
    sea = yy >= 38
    waves = 0.30 + 0.20 * np.sin(xx * 0.8 + yy * 2.1)
    img = np.where(sea[..., None], dither(waves, NIGHT, DEEP), img)
    glint = sea & (np.abs(xx - 14 - (yy - 38) * 0.6) < 2.2 - (yy - 38) * 0.12)
    img = np.where(glint[..., None], dither(np.full_like(xx, 0.35), DEEP, AMBER), img)
    # rocky headland the tower stands on
    top = 36.0 + 0.012 * (xx - 34) ** 2 * 3 + np.where(xx < 30, (30 - xx) * 0.55, 0)
    land = (yy >= top) & (xx > 20)
    img[land] = ROCK
    edge = land & ~np.roll(land, 1, axis=0)
    img[edge] = GREY
    # tower: tapered, banded, standing on the rock at y=36
    for y in range(20, 37):
        half = 2 + (y - 20) // 6
        band = BLUE if ((y - 20) // 4) % 2 == 0 else WHITE
        img[y, lx - half:lx + half + 1] = band
        img[y, lx + half] = band * 0.72                                  # shaded side
    img[19, lx - 3:lx + 4] = GREY                                         # gallery
    img[17:19, lx - 2:lx + 3] = GREY                                      # lamp room
    img[17:19, lx - 1:lx + 2] = AMBER                                     # lamp
    img[16, lx - 2:lx + 3] = GREY                                         # roof
    img[15, lx - 1:lx + 2] = GREY
    img[14, lx] = GREY
    return img


def concept_folder():
    yy, xx = np.mgrid[0:G, 0:G].astype(float)
    img = dither(np.clip((xx + yy) / (2 * G), 0, 1) * 0.5, INK, NIGHT)
    # folder back + tab
    x0, x1, y0, y1 = 9, 43, 15, 41
    img[y0:y0 + 4, x0:x0 + 13] = DEEP
    img[y0 + 3:y1, x0:x1] = DEEP
    # front panel: blue dithered gradient, slightly lower
    front = (yy >= 20) & (yy < y1) & (xx >= x0) & (xx < x1)
    img = np.where(front[..., None], dither(np.clip((yy - 20) / 21.0, 0, 1), SKY, BLUE), img)
    # hairline label lines
    for y in (27, 31, 35):
        img[y, x0 + 5:x0 + (20 if y == 35 else 26)] = WHITE * 0.92
    # status dot (needs-you amber), top right of the front panel
    for dy in range(-2, 3):
        for dx in range(-2, 3):
            if dx * dx + dy * dy <= 5:
                img[24 + dy, 37 + dx] = AMBER
    return img


def concept_monogram():
    yy, xx = np.mgrid[0:G, 0:G].astype(float)
    img = dither(np.clip(yy / G, 0, 1) * 0.45, INK, NIGHT)
    for p in (8, 43):
        for q in (8, 43):
            img[q, p - 2:p + 3] = GREY
            img[q - 2:q + 3, p] = GREY
    # D from a stadium: straight back, half-ellipse bowl
    x0, x1, y0, y1, w = 15, 38, 11, 41, 6
    cy, ry = (y0 + y1) / 2, (y1 - y0) / 2
    cx = 24
    rx = x1 - cx
    outer = ((xx >= x0) & (xx <= cx) & (yy >= y0) & (yy <= y1)) | (((xx - cx) / rx) ** 2 + ((yy - cy) / ry) ** 2 <= 1) & (xx > cx)
    rxi, ryi = rx - w, ry - w
    inner = ((xx >= x0 + w) & (xx <= cx) & (yy >= y0 + w) & (yy <= y1 - w)) | (((xx - cx) / rxi) ** 2 + ((yy - cy) / ryi) ** 2 <= 1) & (xx > cx)
    shape = outer & ~inner
    t = np.clip((xx - 12) / 30.0 + (yy - 10) / 90.0, 0, 1)
    img = np.where(shape[..., None], dither(t, SKY, BLUE), img)
    img[24:28, 25:29] = AMBER                                            # the "running" pixel
    return img


def squircle_mask(size, n=5.0, ss=4):
    """Antialiased superellipse mask, the macOS app icon shape."""
    k = size * ss
    c = (np.arange(k) + 0.5) / k * 2 - 1
    x, y = np.meshgrid(c, c)
    inside = (np.abs(x) ** n + np.abs(y) ** n) <= 1.0
    return inside.reshape(size, ss, size, ss).mean(axis=(1, 3))


def to_icon(art):
    body = np.repeat(np.repeat(art, S, axis=0), S, axis=1)      # crisp upscale
    size = G * S
    mask = squircle_mask(size)
    rgba = np.zeros((CANVAS, CANVAS, 4), dtype=float)
    rgba[OFF:OFF + size, OFF:OFF + size, :3] = body
    rgba[OFF:OFF + size, OFF:OFF + size, 3] = mask * 255
    return rgba.clip(0, 255).astype(np.uint8)


def write_png(path, rgba):
    h, w, _ = rgba.shape
    raw = b"".join(b"\x00" + rgba[y].tobytes() for y in range(h))
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    open(path, "wb").write(png)


def sheet(icons, bg=(236, 238, 242)):
    """Side-by-side preview at half size on a light background."""
    half = [ic[::2, ::2] for ic in icons]
    pad = 48
    w = len(half) * 512 + (len(half) + 1) * pad
    out = np.zeros((512 + 2 * pad, w, 4), dtype=np.uint8)
    out[..., :3] = bg
    out[..., 3] = 255
    for i, ic in enumerate(half):
        x = pad + i * (512 + pad)
        a = ic[..., 3:4] / 255.0
        region = out[pad:pad + 512, x:x + 512, :3].astype(float)
        out[pad:pad + 512, x:x + 512, :3] = (ic[..., :3] * a + region * (1 - a)).astype(np.uint8)
    return out


if __name__ == "__main__":
    icons = {"a-lighthouse": concept_lighthouse(), "b-folder": concept_folder(), "c-monogram": concept_monogram()}
    rendered = []
    for name, art in icons.items():
        ic = to_icon(art)
        write_png(f"{OUT}/{name}.png", ic)
        rendered.append(ic)
    write_png(f"{OUT}/concepts.png", sheet(rendered))
    write_png(f"{OUT}/concepts-dark.png", sheet(rendered, bg=(24, 26, 31)))
    print("ok")
