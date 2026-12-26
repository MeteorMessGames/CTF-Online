# OPL2 reference harness

Checks `rust/ctf-client/src/opl2.rs` against DOSBox-X's Nuked OPL core, sample by sample.

1. `python3 gen_tests.py DIR` writes `DIR/oplt.asm`, `oplt.com` (needs nasm), `tests.json`, `tests.txt`.
   Each test plays one channel-0 patch: key-on block, key-off block, then a fast-release block so the next test starts silent.
2. `./run_ref.sh DIR DIR/ref_nuked.wav 80` records DOSBox-X (Nuked, 49716 Hz, SDL dummy audio, so it is silent).
3. `CTF_OPL_DIR=DIR cargo test --release -p ctf-client opl_reference -- --nocapture`

The recording went through DOSBox-X's mixer: gain 1.5 and a DC blocker `y = x - x' + 0.99998 y'`, floored to 16 bits. The test compares
first differences, `c[n] - 0.99998 c[n-1]` against `1.5 (s[n] - s[n-1])` (floor error < 1), so nothing accumulates.
Burst times are not known exactly (DOS waits are whole PIT ticks), so each burst's time and the chip's free-running counter phase are searched.
`CTF_OPL_V=<test>` prints the first mismatches after each burst.

The chip's absolute phase is fixed at 660347 (`CTF_OPL_PH` overrides it, for a new recording the phase must be re-fitted: it is the sample count of the chip's free-running counters at capture sample 0, and it is only fixed modulo 8192 by the envelope tests, then modulo 13440 by the tremolo). The test fails if more than 6000 samples differ.
