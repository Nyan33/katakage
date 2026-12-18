"""Reproduce the grayscale atlas using DejaVu Sans 2.37, Pillow 13.0.0."""
from pathlib import Path
import sys
from PIL import Image, ImageDraw, ImageFont
font=ImageFont.truetype(sys.argv[1], 48); out=bytearray()
for n in range(32,127):
    c=chr(n); x0,y0,x1,y1=font.getbbox(c,anchor='ls'); w=x1-x0; h=y1-y0
    im=Image.new("L",(w,h)); draw=ImageDraw.Draw(im); draw.text((-x0,-y0),c,font=font,fill=255,anchor='ls')
    out.extend([w,h,x0+128,y0+128]);out.extend(round(font.getlength(c)*64).to_bytes(2,'little'));out.extend(im.tobytes())
Path(sys.argv[2]).write_bytes(out)
