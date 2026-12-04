## 1. One

## 2. Benchmarks on the three boards

**State.** glmark2-es2 runs all 33 scenes on every board with no failed
scene and no GL error (`tools/cts/RESULTS.md`, "Common set"). The `README.md`
table holds one score per board from main `445c5653` (2026-10-20): AM62P 461,
Raspberry Pi 4 193, i.MX8MP 42.

Left for the criterion:

- Pictures by eye: only the i.MX8MP by-eye check stays open (#17); its
  pictures are checked by value only.
- One main commit for the three scores again, with terrain and refract
  checked (#1196).

Slow scenes: the Pi 4 terrain, 34.77 ms at `87881c78` (#1209), is no longer a slow scene.

## 3. Public release
