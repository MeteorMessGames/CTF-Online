#!/usr/bin/env python3
"""mkfont.py - build the UI font (rust/ctf-client/assets/vgafont.bin). Everything in it comes from one open font.
Layout: 4096 bytes (256 glyphs of 8x16, one byte per row) then per shortcut letter 21 bytes: the letter and 10 rows of 16 bits (big-endian, glyph starts at bit 2).
 - The 8x16 face is the standard PC VGA face as the open "Uni-VGA" console font (Dmitry Bolkhovityanov, MIT-style licence, see NOTICES.md),
   read from a PSF file (Debian: /usr/share/consolefonts/Lat15-VGA16.psf.gz), with the apostrophe and the bar drawn by hand in the IBM form.
 - The shortcut letters (E I O S T V, the only ones any menu draws) are the same font's letters, rows 2 to 11.
  python3 tools/mkfont.py [font.psf.gz]"""
import sys, os, gzip
PSF = sys.argv[1] if len(sys.argv) > 1 else '/usr/share/consolefonts/Lat15-VGA16.psf.gz'
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'rust', 'ctf-client', 'assets', 'vgafont.bin')
d = gzip.open(PSF).read()
assert d[:2] == b'\x36\x04' and d[3] == 16, 'need a PSF1 8x16 font'
face = bytearray(d[4:4 + 256 * 16])
def rows(pic): return bytes(int(r.replace('.', '0').replace('#', '1'), 2) for r in pic)
# the two ASCII glyphs where the Linux face differs from the IBM one
face[0x27 * 16:0x28 * 16] = rows(['........', '..##....', '..##....', '..##....', '.##.....'] + ['........'] * 11)
face[0x7c * 16:0x7d * 16] = rows(['........', '........'] + ['...##...'] * 4 + ['........'] + ['...##...'] * 5 + ['........'] * 4)
# shortcut letters: the face's own capitals (10 rows from row 2), one column further right
out = bytearray(face)
for ch in b'EOSVTI':
    out += bytes([ch]) + b''.join((face[ch * 16 + 2 + y] << 5).to_bytes(2, 'big') for y in range(10))
open(OUT, 'wb').write(out); print('wrote', OUT, len(out))
