# Results

## Common set (stage 2 input)

| Board | glmark2-es2 | gl_test | GPU resets |
|---|---|---|---:|
| AM62P | 489, 33 scenes; main `61b58efb`, 2026-12-03 | 50 of 50 | 0 |
| i.MX8MP | 42, 33 scenes; main `445c5653`, 2026-10-20 | 49 of 49 | 0 |
| Pi 4 | 195, 33 scenes; main `0ee17984`, 2026-11-26 | 13 of 13 | 0 |

- The README glmark2 table's runs: the GM row of the common set on the
  i.MX8MP from main `445c5653` (2026-10-20); the Pi 4 column is the run of
  main `c4af4917` (2026-10-22, below). Per scene, ms/frame. The earlier
  columns are the AM62P's 468 run of `6a7021ec`
  (this table before) and the Pi 4's 193 run of `445c5653`.
