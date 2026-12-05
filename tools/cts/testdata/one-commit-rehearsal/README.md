# Fixture README

glmark2-es2 at 800x600 runs all 33 scenes on the AM62P, the Pi 4 and the
i.MX8MP, with 0 failed scenes and 0 GL errors. The scores come from
several main commits (`tools/cts/RESULTS.md`):

| Board | Score |
| --- | --- |
| AM62P | 489 (main `61b58efb`, 2026-12-03; 467 at `86d0b482`) |
| Raspberry Pi 4 | 193 (`445c5653`, 2026-10-20) |
| i.MX8MP | 42 (`445c5653`, 2026-10-20) |

On the Pi 4 terrain takes about 34.5 ms a frame at main `bdd2ba1c` (shadow about
7.3 ms, refract about 17.2 ms); terrain took 179.26 ms at `445c5653`.
