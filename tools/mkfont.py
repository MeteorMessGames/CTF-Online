#!/usr/bin/env python3
"""mkfont.py - build the clean-room UI font (rust/ctf-client/assets/vgafont.bin). Without the second argument it renders DejaVu Sans Mono Bold (Bitstream Vera / DejaVu licence,
see notes/12-notices.md) and uses nothing of the original. With the path of a vgafont.bin made from the running original, that face and its shortcut letters are used as they are (project decision 2026-12-25) and only the missing shortcut letters are rendered. Layout as menu.rs reads it: 256 glyphs of 16 bytes (8x16), then per shortcut
letter 21 bytes: the letter and 10 rows of 16 bits (big-endian, glyph starts at bit 2).
  python3 tools/mkfont.py [DejaVuSansMono-Bold.ttf] [original vgafont.bin]"""
import sys, os
from PIL import Image, ImageDraw, ImageFont
TTF = sys.argv[1] if len(sys.argv) > 1 and sys.argv[1] != '-' else '/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf'
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'rust', 'ctf-client', 'assets', 'vgafont.bin')
ORIG = sys.argv[2] if len(sys.argv) > 2 else None   # optional: a vgafont.bin made from the running original; its face and shortcut letters are used as they are
def glyph(ch, size, w, h, dx=0, dy=0):
    im = Image.new('1', (w, h), 0); d = ImageDraw.Draw(im); d.fontmode = '1'
    d.text((dx, dy), ch, font=ImageFont.truetype(TTF, size), fill=1)
    return im
out = bytearray(4096)
okeys = {}
if ORIG:
    ob = open(ORIG, 'rb').read(); out[:] = ob[:4096]
    okeys = {ob[4096 + i * 21]: ob[4096 + i * 21: 4096 + (i + 1) * 21] for i in range((len(ob) - 4096) // 21)}
for n in (range(32, 127) if not ORIG else []):
    im = glyph(chr(n), 13, 8, 16)
    for y in range(16): out[n * 16 + y] = sum(1 << (7 - x) for x in range(8) if im.getpixel((x, y)))
for ch in 'ABCDEFGHIJKLMNOPQRSTUVWXYZ':
    if ord(ch) in okeys: out += okeys[ord(ch)]; continue
    if ORIG: continue   # only the letters the menus draw (E I O S T V) are kept; the rest were never displayed
    im = glyph(ch, 14, 10, 24)
    box = im.getbbox(); top = box[1]
    rows = [sum(1 << (15 - (x + 2)) for x in range(10) if im.getpixel((x, top + y))) for y in range(10)]
    out += bytes([ord(ch)]) + b''.join(r.to_bytes(2, 'big') for r in rows)
open(OUT, 'wb').write(out); print('wrote', OUT, len(out))
