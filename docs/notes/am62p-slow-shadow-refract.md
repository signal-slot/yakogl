<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P: where the shadow and refract frames go, joint summary for stage 2 (host and code breakdown)

Plan #518 item `ssr-note`, issues #1006 (shadow) and #1198 (refract). Host
runs and code reading only, taken from the per-scene notes; no code or
driver change, no board run. This note writes no board figure, score or run
commit. It is the joint summary beside terrain's
`am62p-slow-terrain.md`; the per-scene tables stay where they are:
`am62p-slow-shadow.md` (shadow), `am62p-slow-refract.md` (refract) and the
earlier joint note `am62p-shadow-refract.md`, kept as written. Read the
terrain note's candidates 1, 7 and 8, `am62p-pvr-mipmap-kicks.md` and
`pvr-hwperf.md` with it.

**Result.** Neither scene is CPU work: on the host both frames cost well
under 0.1 ms of CPU, so the board's frame is the CPU waiting for kicks.
Shadow is 3 kicks a frame and one wait a frame (the swap's); refract is 13
kicks (a window clear, the depth pass, ten mip-level kicks, the main pass)
and about 11 waits. They share one avoidable kick, the window's clear-only
kick that comes from re-attaching the same texture to an FBO every frame, and
they share the cost of a queued kick that terrain's candidates 1, 7 and 8
price. They differ in what else is in the frame: shadow has nothing else to
cut, so what remains after the clear kick is a GPU split nobody has
measured; refract has a mip chain and the work of each level's render area.

## The harness

One entry runs both, the host side of every claim here:

```sh
tools/hostharness/am62p-shadow-refract/run.sh "$GLMARK2_SRC" build/am62p-shadow-refract [profile|perf|kicks...]
```

Results land in `<out>/shadow/{prof,perf,kicks}` and `<out>/refract/{prof,perf,kicks}`
(`kicks/kicks.txt` in each). It is `set -e`: a failed shadow run stops before
refract. Caveats the per-scene notes carry: shadow goes through
`am62p-scenes/run.sh` and its entry regex `^shadow(:|$)` would also take a
`shadow:...` entry of the default list (the run saw one entry only); refract
uses terrain's `kicks.py`, shadow the copy in `am62p-scenes`; the first
`gm2: draw` line of a kicks log is miscounted (frames 1 and later are read).
perf needs `kernel.perf_event_paranoid` of 2 or lower and ranks nothing here.

## What the two scenes share

- **The clear-only kick from re-attaching an FBO texture.** glmark2 attaches
  the same texture to its FBO on every frame (shadow's depth texture,
  `scene-shadow.cpp:146`; refract's two textures) and
  `replace_attachment` flushes the window's parked clear each time, so the
  clear goes out as a kick of its own with 800x600 colour and depth stores
  and later loads. Shadow 3 -> 2 kicks, refract 13 -> 12. The guard is the
  default-off option of item `shadow-clear-guard`; the host check is
  `run.sh ... kicks` reading `fb1+0 fb0+1 fb0+0` for shadow (2 kicks a frame)
  and `fb1+1 fb0+11` for refract.
- **The waits are fence waits on the firmware's take-up.** Every backend wait
  is `wait_fence` -> `pvr_render_wait` -> `wait_for`; the CPU is at most
  four kicks ahead (the frame sets). The price of a queued kick, the 1 ms
  poll and the interrupt wait are terrain's candidates 1 and 7, and apply to
  both scenes. Neither meets the 20 ms re-post (terrain's candidate 1, the
  re-post half): the swap's wait is for a kick posted before the next is.
- **Depth is sampled in place** (`pvr-depth-sample.md`): no CPU resolve, no
  copy, in both. Both render into a 1600x1200 texture, glmark2's size.
- **The open measurement is the same:** the GPU's split of the frame, which
  needs the per-scene HWPerf drain (`pvr-hwperf.md`) from the board items
  of plan #518.

## What differs

| | shadow | refract |
|---|---|---|
| kicks a frame | 3: clear-only, shadow map, window | 13: clear, depth pass, 10 mip levels, main pass |
| mip chain | none | `glGenerateMipmap` of the colour texture each frame |
| waits | the swap's, once | frame-set waits inside `glGenerateMipmap`, plus the swap's |
| lever on kick count | only the clear kick | the clear kick and the chain's renders |
| lever on GPU work | unknown until HWPerf: the shadow map's depth store or its geometry, or the window kick's loads | known from the code: each level's render area walks level 1's whole screen; three levels a render did not help on its own |
| terrain's candidate 8 (transfer queue) | not applicable | applicable to the chain |

## Fix candidates, ranked (combined)

No milliseconds are predicted. "Pictures" is the `am62p` column of
`tools/cts/glmark2-pictures.txt`. A candidate that wins on the board lands
as its own pull request behind a knob that defaults off until a board run
confirms it; render.rs and `pvr_render.c` changes are ordered after plan
#250's open item.

1. **No clear-only kick for an unchanged attachment** (both scenes; knob
   exists, default off). One kick fewer in each, no 800x600 stores and
   loads. Cheapest and the same code for both; pictures expected unchanged;
   ES 2.0 `fbo.render.*` and the clear cases. Confirmed by the counters'
   `kicks` and `tiles` and the scene's frame time on the board.
2. **Each mip level's own render area** (refract; terrain's candidate 6).
   The largest piece of GPU work the code can remove from refract: levels 2
   to 10 walk 800x600 tiles for levels as small as 1x1. Touches
   `src/pvr/backend.rs`, and render.rs if the screen words are needed
   (after plan #250). dEQP-GLES2 `texture.mipmap.2d.generate.*` rerun.
3. **Measure shadow's GPU split with HWPerf, before touching its two
   remaining kicks.** No file change first; it decides whether shadow has any
   candidate left beyond 1.
4. **The price of a queued kick: re-ring, early re-post, interrupt wait**
   (terrain's candidates 1 and 7; arms B, C, D of the A/B session). Shadow
   moving with an arm says its frame waits on the firmware, not the GPU.
   Refract's ten frame-set waits keep three kicks queued, so only its swap
   wait can gain: low for refract, the one real test for shadow.
5. **Fewer chain renders** (refract: three levels a render once candidate 2
   makes each level cheap, or the transfer queue of terrain's candidate 8,
   decided by the TQ blit timing). Pictures at risk for three levels; this
   follows candidate 2.

Not candidates: the CPU's GL work, the 20 ms re-post, logging, the sizes of
the 1600x1200 targets, the CPU depth resolve.

## Open

- How shadow's frame splits between the shadow map kick and the window kick,
  and how much of it is the firmware's take-up of each queued kick (HWPerf,
  candidates 3 and 4).
- Whether refract's frame is bound by the GPU's tiles (candidate 2) or by
  the swap's wait (candidate 4); refract's HWPerf drain answers it.
- Whether candidate 1 alone moves either frame on the board.
