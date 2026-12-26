#!/usr/bin/env python3
"""Generate oplt.com (a DOS program that plays a table of OPL2 register tests) and tests.json (the same table).
Each test = list of blocks (writes, wait_ticks). Channel 0 only: modulator slot offset 0x00, carrier 0x03."""
import json, subprocess, sys, os
OUT = sys.argv[1] if len(sys.argv) > 1 else '.'
def patch(m=None, c=None, fb=0, cnt=1, fnum=0x2ae, block=4):
    m = dict(dict(am=0, vib=0, egt=1, ksr=0, mult=1, ksl=0, tl=63, ar=15, dr=0, sl=0, rr=7, wf=0), **(m or {}))
    c = dict(dict(am=0, vib=0, egt=1, ksr=0, mult=1, ksl=0, tl=0, ar=15, dr=0, sl=0, rr=7, wf=0), **(c or {}))
    w = [(0x01, 0x20), (0xBD, 0x00), (0x08, 0x00)]
    for off, o in ((0x00, m), (0x03, c)):
        w += [(0x20 + off, o['am'] << 7 | o['vib'] << 6 | o['egt'] << 5 | o['ksr'] << 4 | o['mult']), (0x40 + off, o['ksl'] << 6 | o['tl']),
              (0x60 + off, o['ar'] << 4 | o['dr']), (0x80 + off, o['sl'] << 4 | o['rr']), (0xE0 + off, o['wf'])]
    w += [(0xC0, fb << 1 | cnt), (0xA0, fnum & 0xff)]
    keyon = [(0xB0, 0x20 | block << 2 | fnum >> 8)]
    keyoff = [(0xB0, block << 2 | fnum >> 8)]
    return w, keyon, keyoff
tests = []
def add(name, on=6, off=6, **kw):
    w, k1, k0 = patch(**kw)
    kill = [(0x80, 0x0f), (0x83, 0x0f), (0xB0, 0)]   # fast release so the next test starts from silence
    tests.append(dict(name=name, blocks=[dict(w=w + k1, wait=on), dict(w=k0, wait=off), dict(w=kill, wait=3)]))
add('sine', c=dict(wf=0))
for wf in (1, 2, 3): add('wave%d' % wf, c=dict(wf=wf))
for fb in range(8): add('fm_fb%d' % fb, m=dict(tl=24), fb=fb, cnt=0)
for ml in (0, 2, 3, 7, 10, 12, 15): add('mult%d' % ml, c=dict(mult=ml))
for tl in (8, 16, 32, 63): add('tl%d' % tl, c=dict(tl=tl))
for blk, fn in ((0, 0x1ff), (1, 0x200), (3, 0x155), (5, 0x3ff), (7, 0x2ae)): add('pitch_b%d_f%x' % (blk, fn), fnum=fn, block=blk)
for ar in (1, 4, 8, 12, 14): add('ar%d' % ar, on=36, c=dict(ar=ar))
for dr in (3, 6, 9, 12): add('dr%d_sl8' % dr, on=36, c=dict(egt=1, dr=dr, sl=8))
for rr in (2, 5, 9, 13): add('rr%d' % rr, on=6, off=36, c=dict(rr=rr))
add('perc_dr5', on=36, c=dict(egt=0, dr=5, sl=4, rr=6))
add('ksr', on=18, c=dict(ksr=1, ar=9, dr=7, sl=5, rr=7), block=6)
add('ksl2', c=dict(ksl=2, tl=4), block=6, fnum=0x300)
add('ksl3', c=dict(ksl=3, tl=4), block=6, fnum=0x300)
add('ksl1', c=dict(ksl=1, tl=4), block=6, fnum=0x300)
add('am_vib', on=36, c=dict(am=1, vib=1, tl=10))
json.dump(tests, open(os.path.join(OUT, 'tests.json'), 'w'))
with open(os.path.join(OUT, 'tests.txt'), 'w') as f:
    for t in tests:
        f.write('T %s\n' % t['name'])
        for b in t['blocks']:
            f.write('B %d %s\n' % (b['wait'], ' '.join('%d:%d' % (r, v) for r, v in b['w'])))
# assemble
lines = ['org 100h', 'start:', '  mov cx,40', '  call waitt', '  mov si,0x1', '  ; clear regs', '  mov bl,1', '.clr: mov al,bl', '  xor ah,ah', '  call opl', '  inc bl', '  cmp bl,0xF6', '  jb .clr', '  mov si,data', 'next:', '  lodsb', '  cmp al,0xFF', '  je done', '  xor ch,ch', '  mov cl,al', '  jcxz nowr', 'wr:', '  lodsb', '  mov ah,[si]', '  inc si', '  call opl', '  loop wr', 'nowr:', '  lodsw', '  mov cx,ax', '  call waitt', '  jmp next', 'done:', '  mov cx,18', '  call waitt', '  mov ax,4c00h', '  int 21h',
         'opl:', '  push cx', '  mov dx,388h', '  out dx,al', '  mov cx,6', '.d1: in al,dx', '  loop .d1', '  inc dx', '  mov al,ah', '  out dx,al', '  dec dx', '  mov cx,35', '.d2: in al,dx', '  loop .d2', '  pop cx', '  ret',
         'waitt:', '  push cx', '  xor ax,ax', '  int 1ah', '  mov bx,dx', '  pop cx', '.l: push cx', '  xor ax,ax', '  int 1ah', '  pop cx', '  mov ax,dx', '  sub ax,bx', '  cmp ax,cx', '  jb .l', '  ret', 'data:']
for t in tests:
    for b in t['blocks']:
        lines.append('  db %d' % len(b['w']))
        for r, v in b['w']: lines.append('  db 0x%02x,0x%02x' % (r, v))
        lines.append('  dw %d' % b['wait'])
lines.append('  db 0xFF')
open(os.path.join(OUT, 'oplt.asm'), 'w').write('\n'.join(lines) + '\n')
subprocess.run(['nasm', '-f', 'bin', os.path.join(OUT, 'oplt.asm'), '-o', os.path.join(OUT, 'oplt.com')], check=True)
print(len(tests), 'tests', os.path.getsize(os.path.join(OUT, 'oplt.com')), 'bytes')
