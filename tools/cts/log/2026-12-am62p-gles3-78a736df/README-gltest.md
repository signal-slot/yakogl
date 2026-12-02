# AM62P gl_test ES 3.0 cases 196-205 at 78a736df

Plan #400, item board-gltest3. Verdin AM62P (PowerVR BXS-4-64), build 78a736dfc.

Image: gl_test, `CONFIG_GL_TEST_CASES=196,...,205` (tools/cts/common-images.sh --cases),
sha256 068dd5fd6ee238c7e5a082e0806fd0bc67bbf0ebd3a443b6f62cbb8d98d1dec6.
Run: tools/board.sh am62p tree (BOARD_BOOT=uboot-mmc, RUN_BOUND=900, RETURN_BOUND=240),
one boot, 101 s from start to verdict (back after 76 s); board.sh verdict done, resets=0.
Verdict lines: tools/cts/am62p-gltest-es3-verdicts.py, exit 0. Raw console: gitignored records/am62p/.
`gl_test: all: 0 of 10 cases failed`, GPU recoveries 0 (HWR counter 0).

case 196 occl 78a736df PASS verdict=done resets=0
case 197 vtxgrid 78a736df PASS verdict=done resets=0
case 198 a2cconst 78a736df PASS verdict=done resets=0
case 199 es3trunc 78a736df PASS verdict=done resets=0
case 200 intrt 78a736df PASS verdict=done resets=0
case 201 usamp 78a736df PASS verdict=done resets=0
case 202 blitconv 78a736df PASS verdict=done resets=0
case 203 tfcap 78a736df PASS verdict=done resets=0
case 204 srgb 78a736df PASS verdict=done resets=0
case 205 mappbo 78a736df PASS verdict=done resets=0
