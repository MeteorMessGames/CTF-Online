#!/usr/bin/env python3
"""Collect the licence texts of every Rust crate in the released programs: python3 tools/third_party.py > THIRD-PARTY-LICENSES.txt"""
import json, os, subprocess, sys
rust = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'rust')
seen = {}
for target in ('x86_64-unknown-linux-gnu', 'x86_64-pc-windows-gnu'):
    m = json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version', '1', '--offline', '--filter-platform', target], cwd=rust))
    pk = {p['id']: p for p in m['packages']}; nodes = {n['id']: n for n in m['resolve']['nodes']}
    todo = [i for i, p in pk.items() if p['name'] == 'ctf-client']; done = set()
    while todo:
        i = todo.pop()
        if i in done: continue
        done.add(i); todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
        if pk[i]['source']: seen[(pk[i]['name'], pk[i]['version'])] = pk[i]
print('Libraries used by the released programs, with their licences.\n')
bad = []
for (n, v), p in sorted(seen.items()):
    d = os.path.dirname(p['manifest_path'])
    fs = sorted(f for f in os.listdir(d) if f.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT', 'UNLICENSE')) and os.path.isfile(os.path.join(d, f)))
    if not fs: bad.append(n)
    print('=' * 100 + f"\n{n} {v}\nLicence: {p['license']}\nAuthors: {', '.join(p['authors']) or '-'}\nSource: {p['repository'] or 'https://crates.io/crates/' + n}\n")
    for f in fs: print(f'--- {f} ---\n' + open(os.path.join(d, f), errors='replace').read().strip() + '\n')
print(f'{len(seen)} crates; without a licence file of their own: {bad}', file=sys.stderr)
