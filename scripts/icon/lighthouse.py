"""Dossier app icon: pixel-art lighthouse at night, Bayer-dithered, on a
32x32 art grid scaled 26x into the macOS icon shape (832 px body on 1024)."""
import sys
import numpy as np
import gen  # palette helpers, PNG writer, squircle mask, sheet

OUT = sys.argv[1]
G, S = 32, 26
CANVAS = 1024
OFF = (CANVAS - G * S) // 2
c = gen.hexrgb

INK, NIGHT, DEEP, DUSK = c("#0a0e17"), c("#0f1930"), c("#1a2c56"), c("#2a4482")
BLUE, BLUE_SH, WHITE, WHITE_SH = c("#3b82f6"), c("#2a5fb8"), c("#eef2f8"), c("#b9c3d4")
AMBER, AMBER_DIM = c("#f7bd45"), c("#9c7029")
ROCK, ROCK_RIM, IRON = c("#222c44"), c("#3a4767"), c("#4a5674")


def dither(t, a, b):
    yy, xx = np.mgrid[0:G, 0:G]
    return np.where((np.asarray(t) > gen.BAYER[yy % 8, xx % 8])[..., None], b, a)


def art():
    yy, xx = np.mgrid[0:G, 0:G].astype(float)
    # sky: dusk blue up top fading to ink at the horizon
    img = dither(np.clip(1.0 - yy / 22.0, 0, 1) * 0.9, INK, NIGHT)
    img = np.where((yy < 14)[..., None], dither(np.clip(1.0 - yy / 14.0, 0, 1) * 0.8, img, DEEP), img)
    img = np.where((yy < 6)[..., None], dither(np.clip(1.0 - yy / 6.0, 0, 1) * 0.5, img, DUSK), img)
    for x, y in [(3, 3), (8, 1), (13, 4), (27, 2), (29, 9), (5, 15)]:
        img[y, x] = WHITE * 0.85
    lx, ly = 23, 7.5                                  # lamp centre
    # one wide beam to the upper left: bright core, dim edge, fading with distance
    ang = np.arctan2(ly - yy, lx - xx)                # 0 = pointing straight left
    dist = np.hypot(xx - lx, yy - ly)
    spread = np.abs(ang - 0.24)
    beam = (xx < lx - 3) & (spread < 0.30)
    core = spread < 0.12
    fade = np.clip(1.2 - dist / 23.0, 0, 1)
    img = np.where((beam & ~core)[..., None], dither(fade * 0.5, img, AMBER_DIM), img)
    img = np.where((beam & core)[..., None], dither(fade, img, AMBER), img)
    # sea: calm dithered bands
    sea = yy >= 23
    img = np.where(sea[..., None], dither(0.22 + 0.3 * ((yy - 23) % 3 == 1), NIGHT, DEEP), img)
    # reflection of the beam: a short shimmering streak under it
    streak = sea & (np.abs(xx - 7.5) < 1.6 - (yy - 23) * 0.15) & (yy <= 29)
    img = np.where(streak[..., None], dither(0.55 - (yy - 23) * 0.06, NIGHT, AMBER_DIM), img)
    # headland: a rock mound rising from the sea at the right
    top = 20.0 + ((xx - 23) / 5.0) ** 2
    land = (yy >= np.floor(top)) & (xx >= 13) & (yy <= 31)
    img[land] = ROCK
    img[land & ~np.roll(land, 1, axis=0)] = ROCK_RIM  # rim light on top
    # tower: tapered, two bold blue bands, shaded right side, base on the mound
    for y in range(10, 21):
        half = 1 + (y - 10) // 4
        blue = 12 <= y <= 14 or 18 <= y <= 20
        img[y, lx - half:lx + half + 1] = BLUE if blue else WHITE
        img[y, lx + half] = BLUE_SH if blue else WHITE_SH
    img[9, lx - 2:lx + 3] = IRON                      # gallery
    img[7:9, lx - 2:lx + 3] = IRON                    # lamp room frame
    img[7:9, lx - 1:lx + 2] = AMBER                   # the lamp, lit
    img[6, lx - 2:lx + 3] = IRON                      # roof
    img[5, lx - 1:lx + 2] = IRON
    img[4, lx] = IRON                                 # finial
    return img


def icon(a):
    body = np.repeat(np.repeat(a, S, axis=0), S, axis=1)
    size = G * S
    rgba = np.zeros((CANVAS, CANVAS, 4))
    rgba[OFF:OFF + size, OFF:OFF + size, :3] = body
    rgba[OFF:OFF + size, OFF:OFF + size, 3] = gen.squircle_mask(size) * 255
    return rgba.clip(0, 255).astype(np.uint8)


def shrink(rgba, n):
    """Box-filter downscale to n px (what the Dock/Finder show)."""
    f = CANVAS // n
    return rgba.astype(float).reshape(n, f, n, f, 4).mean(axis=(1, 3)).clip(0, 255).astype(np.uint8)


def strip(icon_rgba, sizes=(1024, 128, 64, 32), bg=(24, 26, 31)):
    """Each size upscaled crisply to 512 so the real pixels show."""
    pad, tile = 24, 512
    out = np.zeros((tile + 2 * pad, pad + len(sizes) * (tile + pad), 4), np.uint8)
    out[..., :3], out[..., 3] = bg, 255
    for i, n in enumerate(sizes):
        t = icon_rgba[::2, ::2] if n == 1024 else np.repeat(np.repeat(shrink(icon_rgba, n), tile // n, 0), tile // n, 1)
        a = t[..., 3:4] / 255.0
        x = pad + i * (tile + pad)
        reg = out[pad:pad + tile, x:x + tile, :3].astype(float)
        out[pad:pad + tile, x:x + tile, :3] = (t[..., :3] * a + reg * (1 - a)).astype(np.uint8)
    return out


if __name__ == "__main__":
    ic = icon(art())
    gen.write_png(f"{OUT}/icon-1024.png", ic)
    gen.write_png(f"{OUT}/icon-sizes.png", strip(ic))
    gen.write_png(f"{OUT}/icon-sizes-light.png", strip(ic, bg=(236, 238, 242)))
