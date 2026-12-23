"""Draws the setup artwork from the logo. Needs pillow and cairosvg: python installer/art.py"""
import io, pathlib
import cairosvg
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
BG, LINE, INK, MUTE, UP, DOWN = "#171B21", "#2A313B", "#E3E7EC", "#8C96A3", "#3FA97C", "#D8655C"
semi = lambda s: ImageFont.truetype(str(ROOT / "assets/fonts/IBMPlexSans-SemiBold.ttf"), s)
regular = lambda s: ImageFont.truetype(str(ROOT / "assets/fonts/IBMPlexSans-Regular.ttf"), s)


def mark(size):
    png = cairosvg.svg2png(url=str(ROOT / "assets/logo/ov-swing-dark.svg"), output_width=size, output_height=size)
    return Image.open(io.BytesIO(png)).convert("RGBA")


def canvas(w, h):
    im = Image.new("RGB", (w, h), BG)
    return im, ImageDraw.Draw(im)


# Welcome and finish side panel, 164 x 314.
im, d = canvas(164, 314)
for y in range(176, 290, 28):
    d.line([(0, y), (164, y)], fill=LINE)
price = [22, 30, 27, 44, 38, 52, 49, 66, 60, 74, 82]
for i, (a, b) in enumerate(zip(price, price[1:])):
    x, c = 12 + i * 14, UP if b >= a else DOWN
    top, bottom = 292 - max(a, b) - 14, 292 - min(a, b) - 14
    d.line([(x + 4, top - 8), (x + 4, bottom + 8)], fill=c)
    d.rectangle([x, top, x + 8, max(bottom, top + 2)], fill=c)
m = mark(96)
im.paste(m, (18, 14), m)
d.text((20, 108), "OpenView", font=semi(24), fill=INK)
d.text((20, 140), "Charts only, no trading", font=regular(11), fill=MUTE)
d.line([(163, 0), (163, 314)], fill=LINE)
im.save(ROOT / "installer/side.bmp")

# Page header, 150 x 57, sits on the right.
im, d = canvas(150, 57)
m = mark(44)
im.paste(m, (10, 6), m)
d.text((62, 18), "OpenView", font=semi(15), fill=INK)
im.save(ROOT / "installer/header.bmp")
