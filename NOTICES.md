# Third-party notices

## Menu font (`rust/ctf-client/assets/vgafont.bin`)
`tools/mkfont.py` builds the file from the open **Uni-VGA** console font (u_vga16, Dmitry Bolkhovityanov) as shipped in the Linux console fonts; the apostrophe and the vertical bar are drawn by hand. It holds 8x16 bitmaps.

Uni-VGA licence:

Copyright © 2000, 2001 by Dmitry Bolkhovityanov.  All Rights Reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is fur-
nished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FIT-
NESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
XFREE86 PROJECT BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CON-
NECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

Except as contained in this notice, the name of Dmitry Bolkhovityanov
shall not be used in advertising or otherwise to promote the sale, use
or other dealings in this Software without prior written authorization
from the Dmitry Bolkhovityanov.

## Sound chip (`rust/ctf-client/src/opl2.rs`)
A reduced Rust version of the **Nuked OPL3** emulator, Copyright (C) 2013-2020 Nuke.YKT (<https://github.com/nukeykt/Nuked-OPL3>), changed by MeteorMessGames in 2026. This file is under the **GNU Lesser General Public License, version 2.1 or later** (`LICENSE-LGPL-2.1.txt`), not the MIT licence. Earlier versions of this repository did not credit it; that was a mistake.
The released programs contain it. To use a changed version of it, edit the file and build the program again (`docs/BUILDING.md`); the source of each release is under the tag of the same name.

## Other
The 8x8 fallback text uses the font8x8 crate (MIT).

The Rust libraries in the released programs and their licences are listed in `THIRD-PARTY-LICENSES.txt` (made by `tools/third_party.py`).
