<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-x2-gltest-ca15caad-vswindow

Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL rev 0x6204), not the
Verdin i.MX8MP. The question: are draws as fast with NXP's vertex-window
words in VS_HALTI5_OUTPUT_COUNT (0x870) and VS_HALTI5_UNK008A0 (0x8A0) as
with ours?

## What ran

- Base: `origin/main` `ca15caad5` (full sha in `slice.txt`), no code change.
- Image: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh vsw-ca15caad 262
  -DCONFIG_COMPILER_OPT='"-DVSFSCOST_NXP_WINDOW=1"'`, Zephyr af17c0c8aa2a,
  build stamp 2027-01-02T10:46:08Z, sha256
  `b4a96aea2a0746a4b0a251ae1311abf234617a719bfef3a27060d27008072623`.
- Two boots of that image: `SEL=0 X2_KEEP_KEY=1 tools/board.sh x2 run <image>
  <logdir>` with `BOARD_HOST` and `BOARD_UART` from the environment
  (kexec-dev: development runs, never rows).
- Case 262 runs each of its 72 arms twice in a row in one boot, `words=ours`
  (hang knob mode 0) then `words=nxp` (mode 4). `bootN.console.txt` holds the
  case's lines. The arms are described in `gl_test_vsfscost.inc` and in the
  README of `2026-12-21-x2-gltest-9a0f677b-vsfscost`.

## Verdict lines (verbatim)

- boot 1: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0106ff01,00000000 back_after=34s (kexec-dev: a development run, never a row)`
- boot 2: `board.sh x2 zephyr rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:CASE resets=0 record=594b010e,0106ff01,00000000 back_after=36s (kexec-dev: a development run, never a row)`
- both: `I: gc_gl_test: 1 of 1 cases passed`

After each run the X2 was back on its Linux (6.12.105-0-at, reached over ssh),
and the runner put the persisted `authorized_keys` back as it was.

## How to read the numbers

`busy` is the case's minimum GPU busy time of one draw in us; "diff" is nxp
against ours. "cycles diff" is the same for the HI busy cycle count the case
prints. Between the two boots the busy times of the arms above 1000 us agree
within 0.5 %, except `L r0 k20 thin1` under nxp (1.9 %). Arms of about 200 us move by up to about 7 % (T r0 k0
thin1) while their cycle counts agree within 0.1 % between the two word sets
in most of them: the busy time of such an arm is good to about +-10 us.

## Result

Slower under NXP's words by more than the repeat error, in both boots and in
busy time and cycles:

- `T r7 k0 zero` and `T r7 k10 zero`: +48 to +53 %.
- `L r7 k0 zero`, `L r7 k10 zero`: +12 to +13 %. `L r7 k0 wide2`: +11 %.
- `L r3 k0 zero`: +6 %.
- `C40 r7 k0 zero`: +3.8 %.

Not resolved:

- `L r0 k20 thin1`: +2.7 % in boot 1, +0.7 % in boot 2 (the nxp time itself
  differs by 1.9 % between the boots).
- `C40 r0 k20 wide2`: +0.7 and +0.8 %, the same sign in both boots and in the
  cycles, but under the 1 % repeat error.
- `T r0 k0 wide2`: +3.6 % in cycles, +0.6 % in busy time (about 355 us);
  `T r0 k0 thin1`: +1.3 % in cycles, the busy time not repeatable.
- `T r0 k*` zero and thin0 arms (about 200 us): busy diffs of -3 to +5 % with
  cycle counts equal to 0.1 %.

`L r0 k20 wide2` is the same under both word sets, and so are `T r7 k0 wide2`,
`T r7 k10 wide2`, `L r7 k10 wide2` and `C40 r7 k10 wide2` (within 0.2 %).

## Against the earlier slice

`2026-12-21-x2-gltest-9a0f677b-vsfscost` was built from an older main, so
its figures are not this build's `ours`: `L r0 k0 zero` was 8384 us there
(image B) and is 7832 us here under the same words; `T r7 k0 zero` was 779 us
with the UNK008A0 change (image I) and 650 us here; `L r7 k0 zero` was 9391
and is 8696 us. The two word sets are therefore compared inside these two
boots only. Against that slice's image without the UNK008A0 change (image B:
`T r7 k0 zero` 2130 us, `L r7 k0 zero` 21040 us) NXP's words keep most of the
gain of commit 5e231a6c4.

## Every arm

| arm | boot 1 ours | boot 1 nxp | diff | boot 2 ours | boot 2 nxp | diff | cycles diff (boot 1 / 2) |
|---|---:|---:|---:|---:|---:|---:|---:|
| T r0 k0 zero | 188 | 194 | +3.19% | 189 | 195 | +3.17% | -0.00% / -0.03% |
| T r0 k0 thin0 | 200 | 199 | -0.50% | 200 | 201 | +0.50% | -0.02% / -0.02% |
| T r0 k0 thin1 | 324 | 304 | -6.17% | 323 | 325 | +0.62% | +1.27% / +1.33% |
| T r0 k0 wide2 | 354 | 356 | +0.56% | 356 | 358 | +0.56% | +3.61% / +3.59% |
| T r0 k0 big | 201 | 198 | -1.49% | 198 | 195 | -1.52% | +0.00% / +0.18% |
| T r0 k3 zero | 194 | 199 | +2.58% | 194 | 201 | +3.61% | -0.05% / -0.03% |
| T r0 k3 thin0 | 200 | 194 | -3.00% | 200 | 200 | +0.00% | -0.04% / +0.02% |
| T r0 k3 thin1 | 2981 | 2974 | -0.23% | 2982 | 2973 | -0.30% | -0.00% / -0.00% |
| T r0 k3 wide2 | 4386 | 4378 | -0.18% | 4389 | 4376 | -0.30% | +0.00% / -0.01% |
| T r0 k3 big | 2902 | 2901 | -0.03% | 2901 | 2901 | +0.00% | +0.00% / -0.00% |
| T r0 k10 zero | 195 | 200 | +2.56% | 196 | 198 | +1.02% | -0.02% / -0.02% |
| T r0 k10 thin0 | 201 | 200 | -0.50% | 197 | 200 | +1.52% | +0.01% / -0.01% |
| T r0 k10 thin1 | 9295 | 9301 | +0.06% | 9298 | 9303 | +0.05% | -0.00% / +0.00% |
| T r0 k10 wide2 | 13853 | 13847 | -0.04% | 13854 | 13848 | -0.04% | -0.00% / +0.00% |
| T r0 k10 big | 9382 | 9385 | +0.03% | 9383 | 9384 | +0.01% | +0.00% / +0.00% |
| T r0 k20 zero | 191 | 200 | +4.71% | 192 | 198 | +3.12% | -0.03% / -0.03% |
| T r0 k20 thin0 | 198 | 199 | +0.51% | 200 | 200 | +0.00% | -0.02% / -0.02% |
| T r0 k20 thin1 | 18314 | 18295 | -0.10% | 18314 | 18293 | -0.11% | -0.00% / -0.00% |
| T r0 k20 wide2 | 27356 | 27345 | -0.04% | 27355 | 27346 | -0.03% | -0.00% / -0.00% |
| T r0 k20 big | 18679 | 18676 | -0.02% | 18695 | 18700 | +0.03% | +0.00% / -0.00% |
| L r0 k0 zero | 7832 | 7839 | +0.09% | 7831 | 7840 | +0.11% | -0.00% / +0.00% |
| L r0 k0 thin0 | 7843 | 7840 | -0.04% | 7840 | 7841 | +0.01% | -0.01% / +0.00% |
| L r0 k0 thin1 | 7933 | 7925 | -0.10% | 7934 | 7927 | -0.09% | -0.12% / -0.13% |
| L r0 k0 wide2 | 7977 | 7968 | -0.11% | 7976 | 7967 | -0.11% | -0.15% / -0.12% |
| L r0 k0 big | 228 | 230 | +0.88% | 227 | 228 | +0.44% | -0.10% / -0.52% |
| L r0 k3 zero | 7833 | 7840 | +0.09% | 7832 | 7838 | +0.08% | -0.00% / -0.00% |
| L r0 k3 thin0 | 7840 | 7839 | -0.01% | 7840 | 7841 | +0.01% | +0.00% / +0.00% |
| L r0 k3 thin1 | 10632 | 10634 | +0.02% | 10632 | 10635 | +0.03% | -0.00% / +0.00% |
| L r0 k3 wide2 | 12010 | 12007 | -0.02% | 12010 | 12008 | -0.02% | -0.00% / -0.00% |
| L r0 k3 big | 2927 | 2927 | +0.00% | 2929 | 2929 | +0.00% | -0.00% / -0.00% |
| L r0 k10 zero | 7833 | 7842 | +0.11% | 7831 | 7839 | +0.10% | -0.00% / +0.00% |
| L r0 k10 thin0 | 7841 | 7839 | -0.03% | 7842 | 7840 | -0.03% | +0.01% / -0.00% |
| L r0 k10 thin1 | 16929 | 16949 | +0.12% | 16922 | 16997 | +0.44% | +0.03% / +0.37% |
| L r0 k10 wide2 | 21479 | 21491 | +0.06% | 21482 | 21483 | +0.00% | +0.04% / -0.01% |
| L r0 k10 big | 9417 | 9412 | -0.05% | 9419 | 9416 | -0.03% | -0.00% / +0.00% |
| L r0 k20 zero | 7830 | 7841 | +0.14% | 7831 | 7840 | +0.11% | -0.00% / -0.01% |
| L r0 k20 thin0 | 7840 | 7842 | +0.03% | 7840 | 7840 | +0.00% | -0.00% / +0.00% |
| L r0 k20 thin1 | 25956 | 26657 | +2.70% | 25963 | 26151 | +0.72% | +2.62% / +0.65% |
| L r0 k20 wide2 | 35029 | 35023 | -0.02% | 35032 | 35032 | +0.00% | -0.01% / +0.01% |
| L r0 k20 big | 18732 | 18705 | -0.14% | 18705 | 18729 | +0.13% | -0.00% / -0.00% |
| T r7 k0 zero | 650 | 966 | +48.62% | 651 | 993 | +52.53% | +52.08% / +52.03% |
| T r7 k0 wide2 | 2465 | 2468 | +0.12% | 2466 | 2469 | +0.12% | -0.01% / -0.01% |
| T r7 k10 zero | 644 | 966 | +50.00% | 653 | 966 | +47.93% | +52.91% / +51.95% |
| T r7 k10 wide2 | 15011 | 14999 | -0.08% | 15011 | 14999 | -0.08% | +0.00% / -0.00% |
| L r7 k0 zero | 8696 | 9789 | +12.57% | 8649 | 9786 | +13.15% | +12.46% / +12.91% |
| L r7 k0 wide2 | 9189 | 10193 | +10.93% | 9186 | 10195 | +10.98% | +10.85% / +10.89% |
| L r7 k10 zero | 8695 | 9786 | +12.55% | 8667 | 9789 | +12.95% | +12.33% / +12.75% |
| L r7 k10 wide2 | 22658 | 22662 | +0.02% | 22659 | 22660 | +0.00% | -0.09% / -0.10% |
| T r1 k0 zero | 259 | 259 | +0.00% | 253 | 259 | +2.37% | -0.02% / +0.04% |
| T r3 k0 zero | 377 | 381 | +1.06% | 373 | 383 | +2.68% | +0.06% / +0.07% |
| L r1 k0 zero | 7896 | 7902 | +0.08% | 7893 | 7903 | +0.13% | -0.00% / -0.00% |
| L r3 k0 zero | 8038 | 8570 | +6.62% | 8045 | 8520 | +5.90% | +6.29% / +6.01% |
| C40 r7 k0 zero | 9959 | 10338 | +3.81% | 9958 | 10335 | +3.79% | +3.92% / +3.89% |
| C40 r7 k10 wide2 | 24029 | 24034 | +0.02% | 24055 | 24033 | -0.09% | -0.09% / -0.08% |
| C10 r0 k0 zero | 2441 | 2445 | +0.16% | 2444 | 2442 | -0.08% | -0.00% / -0.00% |
| C10 r0 k0 wide2 | 2567 | 2569 | +0.08% | 2567 | 2566 | -0.04% | +0.00% / +0.00% |
| C10 r0 k10 zero | 2441 | 2444 | +0.12% | 2443 | 2443 | +0.00% | -0.00% / -0.00% |
| C10 r0 k10 wide2 | 16101 | 16100 | -0.01% | 16101 | 16098 | -0.02% | -0.00% / -0.01% |
| C10 r0 k20 zero | 2441 | 2443 | +0.08% | 2441 | 2442 | +0.04% | +0.01% / +0.00% |
| C10 r0 k20 wide2 | 29603 | 29626 | +0.08% | 29603 | 29625 | +0.07% | +0.00% / -0.00% |
| C20 r0 k0 zero | 4714 | 4718 | +0.08% | 4712 | 4719 | +0.15% | -0.00% / -0.00% |
| C20 r0 k0 wide2 | 4841 | 4841 | +0.00% | 4843 | 4844 | +0.02% | +0.00% / +0.00% |
| C20 r0 k10 zero | 4712 | 4718 | +0.13% | 4711 | 4718 | +0.15% | -0.00% / -0.00% |
| C20 r0 k10 wide2 | 18350 | 18352 | +0.01% | 18349 | 18351 | +0.01% | +0.00% / +0.00% |
| C20 r0 k20 zero | 4707 | 4719 | +0.25% | 4710 | 4719 | +0.19% | -0.00% / -0.01% |
| C20 r0 k20 wide2 | 31851 | 31853 | +0.01% | 31850 | 31877 | +0.08% | +0.00% / +0.00% |
| C40 r0 k0 zero | 9200 | 9206 | +0.07% | 9206 | 9206 | +0.00% | +0.00% / -0.00% |
| C40 r0 k0 wide2 | 9329 | 9330 | +0.01% | 9329 | 9329 | +0.00% | +0.00% / -0.00% |
| C40 r0 k10 zero | 9200 | 9206 | +0.07% | 9202 | 9206 | +0.04% | -0.00% / -0.00% |
| C40 r0 k10 wide2 | 22847 | 22855 | +0.04% | 22847 | 22855 | +0.04% | -0.00% / -0.00% |
| C40 r0 k20 zero | 9201 | 9207 | +0.07% | 9200 | 9208 | +0.09% | -0.00% / -0.00% |
| C40 r0 k20 wide2 | 36390 | 36644 | +0.70% | 36387 | 36679 | +0.80% | +0.76% / +0.86% |
