"""Draws docs/images/social-preview.png, the 1280x640 picture GitHub shows when
the repository link is shared. Run from the repository root:

    python tools/make-social.py . docs/images/social-preview.png
"""

import sys
from PIL import Image, ImageDraw, ImageFilter, ImageFont

repo, out = sys.argv[1], sys.argv[2]
W, H, S = 1280, 640, 2  # draw at 2x, then scale down for smooth edges
w, h = W * S, H * S
ACCENT = (91, 91, 240)

def font(size, weight):
    f = ImageFont.truetype("C:/Windows/Fonts/SegUIVar.ttf", size * S)
    f.set_variation_by_name(weight)
    return f

# Background: near-black with a soft accent glow behind the screenshot.
img = Image.new("RGB", (w, h), (16, 17, 22))
glow = Image.new("L", (w, h), 0)
ImageDraw.Draw(glow).ellipse((w * 0.48, -h * 0.35, w * 1.25, h * 1.15), fill=255)
glow = glow.filter(ImageFilter.GaussianBlur(170 * S))
img.paste(Image.new("RGB", (w, h), (52, 50, 140)), (0, 0), glow.point(lambda v: int(v * 0.75)))

# Screenshot of the Home page, rounded, with a shadow, running off the right edge.
shot = Image.open(f"{repo}/docs/images/home-dark.png").convert("RGB")
sw = int(700 * S)
shot = shot.resize((sw, int(shot.height * sw / shot.width)), Image.LANCZOS)
sx, sy = int(612 * S), int(112 * S)
mask = Image.new("L", shot.size, 0)
ImageDraw.Draw(mask).rounded_rectangle((0, 0, shot.width, shot.height), 18 * S, fill=255)
shadow = Image.new("L", (w, h), 0)
ImageDraw.Draw(shadow).rounded_rectangle((sx, sy + 20 * S, sx + shot.width, sy + shot.height + 20 * S), 18 * S, fill=200)
shadow = shadow.filter(ImageFilter.GaussianBlur(28 * S))
img.paste(Image.new("RGB", (w, h), (0, 0, 0)), (0, 0), shadow)
img.paste(shot, (sx, sy), mask)
d = ImageDraw.Draw(img)
d.rounded_rectangle((sx, sy, sx + shot.width, sy + shot.height), 18 * S, outline=(60, 62, 74), width=2 * S)

# Left column: icon, name, tagline, chips.
x = 72 * S
icon = Image.open(f"{repo}/assets/icon.png").convert("RGBA").resize((96 * S, 96 * S), Image.LANCZOS)
img.paste(icon, (x, 104 * S), icon)
d.text((x, 216 * S), "Link Router", font=font(64, "Semibold Display"), fill=(244, 244, 248))
tag = font(25, "Regular")
for i, line in enumerate(["Open web links in the app", "they belong to, on Windows."]):
    d.text((x, 314 * S + i * 36 * S), line, font=tag, fill=(172, 175, 190))

chips = ["Spotify Jam", "Steam", "Discord", "Brave containers", "Your rules"]
cf = font(17, "Semibold Text")
cx, cy = x, 412 * S
for c in chips:
    tw = d.textlength(c, font=cf)
    bw = int(tw + 28 * S)
    if cx + bw > 560 * S:
        cx, cy = x, cy + 46 * S
    d.rounded_rectangle((cx, cy, cx + bw, cy + 34 * S), 17 * S, fill=(31, 32, 44), outline=(74, 74, 150), width=S)
    d.text((cx + 14 * S, cy + 17 * S), c, font=cf, fill=(214, 214, 250), anchor="lm")
    cx += bw + 10 * S

d.text((x, 560 * S), "github.com/Sirye8/link-router", font=font(17, "Regular"), fill=(120, 123, 140))
d.text((x + d.textlength("github.com/Sirye8/link-router  ", font=font(17, "Regular")), 560 * S), "·  Free and open source (GPL-3.0)", font=font(17, "Regular"), fill=(120, 123, 140))

img.resize((W, H), Image.LANCZOS).save(out, optimize=True)
