"""Draws the Link Router icon: a rounded tile with one path splitting into two.

Writes assets/icon.ico (16 to 256 px), assets/icon.png (512 px), assets/tray.ico
(a simpler white glyph for the notification area) and assets/tray-paused.ico.
Run from the repository root: python tools/make-icon.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

S = 1024
OUT = Path("assets")


def gradient(size, top, bottom):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = (x * 0.35 + y * 0.65) / size
            px[x, y] = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
    return img


def glyph(draw, s, colour, width):
    """A line from the left that splits into an upper and a lower arrow."""
    w = int(width * s)
    sx, mx, ex = 0.22 * s, 0.50 * s, 0.76 * s
    cy, up, down = 0.50 * s, 0.31 * s, 0.69 * s
    draw.line([(sx, cy), (mx, cy)], fill=colour, width=w)
    for y in (up, down):
        draw.line([(mx - w * 0.35, cy), (ex, y)], fill=colour, width=w, joint="curve")
        # arrow head
        h = 0.10 * s
        dx, dy = ex - mx, y - cy
        n = (dx * dx + dy * dy) ** 0.5
        ux, uy = dx / n, dy / n
        px, py = -uy, ux
        tip = (ex + ux * h * 0.55, y + uy * h * 0.55)
        draw.polygon([tip, (ex - ux * h * 0.6 + px * h * 0.75, y - uy * h * 0.6 + py * h * 0.75), (ex - ux * h * 0.6 - px * h * 0.75, y - uy * h * 0.6 - py * h * 0.75)], fill=colour)
    r = w * 0.9
    draw.ellipse([sx - r, cy - r, sx + r, cy + r], fill=colour)


def app_icon():
    tile = gradient(S, (37, 99, 235), (147, 51, 234))
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle([40, 40, S - 40, S - 40], radius=230, fill=255)
    out = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    out.paste(tile, (0, 0), mask)
    glyph(ImageDraw.Draw(out), S, (255, 255, 255, 255), 0.075)
    return out


def tray_icon(paused):
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    glyph(d, S, (255, 255, 255, 255), 0.11)
    if paused:
        d.rounded_rectangle([0.62 * S, 0.62 * S, 0.98 * S, 0.98 * S], radius=60, fill=(245, 158, 11, 255))
        for x in (0.71, 0.83):
            d.rectangle([x * S, 0.69 * S, (x + 0.06) * S, 0.91 * S], fill=(255, 255, 255, 255))
    return img


def main():
    OUT.mkdir(exist_ok=True)
    icon = app_icon()
    icon.resize((512, 512), Image.LANCZOS).save(OUT / "icon.png")
    sizes = [(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)]
    icon.save(OUT / "icon.ico", sizes=sizes)
    tray_icon(False).save(OUT / "tray.ico", sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (48, 48)])
    tray_icon(True).save(OUT / "tray-paused.ico", sizes=[(16, 16), (20, 20), (24, 24), (32, 32), (48, 48)])
    ext = OUT.parent / "extension" / "icons"
    ext.mkdir(parents=True, exist_ok=True)
    for n in (16, 32, 48, 128):
        icon.resize((n, n), Image.LANCZOS).save(ext / f"icon-{n}.png")
        icon.resize((n, n), Image.LANCZOS).convert("LA").convert("RGBA").save(ext / f"icon-off-{n}.png")
    print("wrote", ", ".join(p.name for p in sorted(OUT.iterdir())))


if __name__ == "__main__":
    main()
