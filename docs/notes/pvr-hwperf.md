<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# PowerVR HWPerf: how the firmware's own timestamps would split a kick's ~0.9 ms

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `6c5b8a70`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

Study, no code. Plan #329, #1199. `am62p-slow-terrain.md` ('What a mip-level
kick pays whatever its size', 'Open') finds that a queued mip kick costs about
1.1 ms, of which the GPU is busy about 0.19 ms and the host about 5 us; about
0.9 ms lies between the post and the geometry fence, inside the firmware.
`pvr-fence-wait.md` (lines 226, 333, 432, 661-662) says only the firmware's
HWPerf timestamps can split it. This note says how to turn them on in our
firmware init, which events to ask for, how to read them without an
interrupt, what a gl_test case 216 print would look like, and what each
reading of the 0.9 ms predicts.

Sources: the vendored DDK 25.2 headers under `third_party/ti-img-rogue-ddk-25.2`
(`UPSTREAM`: rogueddk 25.2@6850647) and our firmware init in
`driver/rust/src/gpu/pvr/`. Paths below are relative to the DDK directory
when they start with `include/`, `hwdefs/` or `config/`. A claim marked
**[knowledge]** comes from knowing the DDK's `.c` files (`rgxhwperf.c`,
`rgxfwutils.c`, `rgxtimecorr.c`), which are not in the tree (only
`services/server/devices/rogue/rgxstartstop.c` is vendored); the first board
session has to check it.

## Today

- `fwinit.rs:246-255`: a zeroed `RGXFWIF_HWPERFDATA` (40 bytes,
  `fwif.rs:174`) goes to `OSINIT.sHwPerfData` (`fwif.rs:219`). The comment
  says a filter of 0 keeps the firmware from emitting its boot packet,
  "which would fault on the unset L1 buffer": so this firmware build has the
  HWPerf producer in it and reads the filter at boot.
- `fwinit.rs:257-261`: a zeroed 512-byte `RGXFWIF_RUNTIME_HWPERFCFG` goes to
  `OSINIT.sHwPerfRuntimeCfg` (`fwif.rs:220`).
- `fwinit.rs:292-296`: a zeroed 2048-byte HWPerf counter-block control goes
  to `SYSINIT.sHWPerfCtl` (`fwif.rs:228`). That is for hardware counter
  blocks, not for the events this note needs; it stays zeroed.
- `fwinit.rs:180-183`, `:198`: `RGXFWIF_SYSDATA.ui32ConfigFlags` is
  `INICFG_CTXSWITCH_PROFILE_MEDIUM` (plus `ASSERT_ON_HWR` on a knob), no
  `INICFG_HWPERF_EN`.
- `fwinit.rs:145`, `:221-222`, `:255`: `RGXFWIF_GPU_UTIL_FW`, which holds the
  timer correlation array, is allocated and left zeroed.

## (a) What the firmware needs, and where each goes in our init

| item | DDK definition | value | where in `fwinit.rs::build` |
|---|---|---|---|
| global HWPerf enable | `RGXFWIF_INICFG_HWPERF_EN` = bit 2 (`include/rogue/rgx_fwif_km.h:147`), a flag of `RGXFWIF_SYSDATA.ui32ConfigFlags` (`include/rogue/rgx_fwif_shared.h:676`) | `sys_flags \|= INICFG_HWPERF_EN` | beside `:180-183`, before the write at `:198` |
| event filter | `RGXFWIF_HWPERFDATA.ui64HWPerfFilter` (`include/rogue/rgx_fwif_km.h:1687`), a 64-bit mask of `RGX_HWPERF_EVENT_MASK_VALUE(type)` = `1 << type` (`include/rogue/rgx_hwperf.h:347`) | the mask of (b) | in the object `obj` allocates at `:249`, offset 32 |
| buffer size | `RGXFWIF_HWPERFDATA.ui32HWPerfSize` (`include/rogue/rgx_fwif_km.h:1675`, "Constant after setup, needed in FW") | the buffer's bytes | same object, offset 12 |
| buffer | `RGXFWIF_RUNTIME_HWPERFCFG.sHWPerfBuf` (`include/rogue/rgx_fwif_km.h:1662-1666`, "On-demand allocated HWPerf buffer address, to be passed to the FW") | firmware address of a new firmware-heap object (`heap_fwaddr`, `mem.rs:108`) | the object at `:259`, offset 0 |
| read/write indices | `sHWPerfCtrl.{ui32HWPerfRIdx, ui32HWPerfWIdx, ui32HWPerfWrapCount}` (`include/rogue/rgx_fwif_km.h:1669-1674`) | 0 | offsets 0, 4, 8 of the `:249` object (already zero) |

The offsets follow from the struct (`include/rogue/rgx_fwif_km.h:1669-1688`:
three `u32` indices, size, drop count, three `u32` utilisation and drop
ordinals, then an 8-aligned `u64` filter at 32), which ends at 40 bytes, the
size `fwif.rs:174` pins. New constants go into `fwif.rs`'s `pins!` table
(`fwif.rs:12-17`, `:19-25`), so the gate's `_Static_assert`s check each
against the headers: `offsetof(RGXFWIF_HWPERFDATA, ui64HWPerfFilter)`,
`..., ui32HWPerfSize)`, `..., sHWPerfCtrl.ui32HWPerfWIdx)`,
`offsetof(RGXFWIF_RUNTIME_HWPERFCFG, sHWPerfBuf)`,
`RGXFWIF_INICFG_HWPERF_EN`.

Size. The DDK's AM62P build uses a 2048 KB firmware buffer
(`config/am62p_linux_release/config_kernel.h:75`,
`PVRSRV_APPHINT_HWPERFFWBUFSIZEINKB 2048`) and a filter of 0 by default
(`:109`, `PVRSRV_APPHINT_HWPERFFWFILTER 0`). Case 216's 20 frames of about 40
kicks with the events of (b) need about 0.6 MB (the packet sizes in (b)):
2 MB holds a whole case without the host ever freeing space. Our firmware
heap is 32 MiB (`fwif.rs:56-57`); the init logs how far it is used
(`fwinit.rs:298`), which says whether 2 MB fits.

Two ways to set the filter, both in the headers:
1. at init, in `ui64HWPerfFilter`, with the buffer address set before the
   firmware starts (the boot packet then has somewhere to go,
   `fwinit.rs:246-248`);
2. at run time, `RGXFWIF_KCCB_CMD_HWPERF_UPDATE_CONFIG`
   (`include/rogue/rgx_fwif_km.h:1002-1004`, "Configure HWPerf events ... and
   HWPerf buffer address (if required)") with `RGXFWIF_HWPERF_CTRL`
   (`:703-706`, `eOpCode` `RGXFWIF_HWPERF_CTRL_SET` `:696`, `ui64Mask`),
   posted with `kccb_post` (`ccb.rs:68`). **[knowledge]** The DDK allocates
   the buffer on demand, writes its address into the runtime config and then
   sends this command; the firmware re-reads `sHWPerfBuf` on it.

Route 1 is the smaller change and needs no new KCCB command; route 2 lets a
gl_test case switch the events on only around its frames (the cost of (f)).
The sketch in (d) uses route 1 and keeps route 2 as the fallback if the
firmware ignores a filter set before boot.

Not to set: `RGXFWIF_INICFG_HWP_DISABLE_FILTER` (bit 14,
`include/rogue/rgx_fwif_km.h:160`); the header does not say what it does.
`SYSINIT.sHWPerfCtl` (`fwinit.rs:292-296`) stays zeroed: no counter blocks.

## (b) Events, packet layout, clock

### The events

Type numbers from `include/rgx_hwperf_common.h`; the mask bit is the type.

| event | type | what it stamps | used for |
|---|---|---|---|
| `RGX_HWPERF_HW_TAKICK` | 0x08 (`:104`) | "TA task started" on the hardware | TA start |
| `RGX_HWPERF_HW_TAFINISHED` | 0x09 (`:105`) | TA finished | TA end |
| `RGX_HWPERF_HW_3DKICK` | 0x0B (`:107`) | 3D started | 3D start |
| `RGX_HWPERF_HW_3DFINISHED` | 0x0C (`:108`) | 3D finished | 3D end |
| `RGX_HWPERF_HW_3DSPMKICK`, `_3DSPMFINISHED` | 0x11, 0x18 (`:113`, `:121`) | partial-render 3D | a partial render in a mip kick would show here |
| `RGX_HWPERF_HW_PMOOM_TAPAUSE`, `_TARESUME` | 0x07, 0x19 (`:102`, `:123-124`) | TA paused for memory | the freelist |
| `RGX_HWPERF_FW_BGSTART`, `_BGEND` | 0x01, 0x02 (`:89-90`) | "Background task processing start/end" | **[knowledge]** the firmware's KCCB and client-CCB processing runs as its background task: the firmware's take-up of a post |
| `RGX_HWPERF_FW_IRQSTART`, `_IRQEND` | 0x03, 0x04 (`:91-93`) | "IRQ task processing" | the firmware's handling of the TA/3D done interrupts |
| `RGX_HWPERF_UFO` | 0x38 (`:161`) | "FW UFO Check / Update" | when the firmware checks a kick's fences (`CHECK_SUCCESS`, `CHECK_FAIL`, `:931-934`) and writes its UFOs (`UPDATE`, `:930`) |
| `RGX_HWPERF_CSW_START`, `_FINISHED` | 0x30, 0x31 (`:154-155`) | context store | context switching is on for every DM (`fwinit.rs:185-195`) |
| `RGX_HWPERF_PWR_CHG`, `_GPU_STATE_CHG`, `_CLKS_CHG` | 0x23, 0x1B, 0x1A (`:141`, `:131`, `:130`) | power state, GPU work state, clock | a power transition between kicks |
| `RGX_HWPERF_FWACT` | 0x39 (`:162`) | firmware activity: `HWR_*`, `FILTER_SET`, `KICK_CANCEL` (`:1094-1105`) | a recovery or a cancelled kick inside the window |

The DDK names ready-made masks for these: `RGX_HWPERF_EVENT_MASK_FW_SED`
(the BG/IRQ/DBG range, `include/rogue/rgx_hwperf.h:417`),
`_FW_UFO` (`:419-420`), `_FW_CSW` (`:421-423`), `_HW_KICKFINISH` (all HW
kick/finish events, `:433-436`), `_ALL_PWR` (`:444-447`) and the DDK's own
default `FWACT | PWR_CHG | CLKS_CHG` (`:408-411`). The filter for the probe:

```
HW_KICKFINISH | FW_SED | FW_UFO | FW_CSW | ALL_PWR | MASK_VALUE(FWACT)
```

The host-side `RGX_HWPERF_HOST_ENQ` (`include/rgx_hwperf_common.h:189-191`,
`include/rogue/rgx_hwperf.h:451-452`) is a packet the DDK's server writes
itself, not the firmware; our post time comes from the kick stamps instead
(`kick_times.rs:33-54`, `t_posted`).

### The packet

Every packet starts with `RGX_HWPERF_V2_PACKET_HDR`
(`include/rgx_hwperf_common.h:295-301`), 24 bytes:

| offset | field |
|---|---|
| 0 | `ui32Sig`: `HWPERF_PACKET_V2B_SIG` 0x48575042 'HWPB' (`:278`; any of the four signatures `:285-289` is valid) |
| 4 | `ui32Size`: whole packet in bytes, low 16 bits (`RGX_HWPERF_SIZE_MASK`, `:308`) |
| 8 | `eTypeId`: event type in bits 0-14 (`RGX_HWPERF_TYPEID_EVENT_MASK`, `:356`), also thread, stream, OSID bits (`:357-362`) |
| 12 | `ui32Ordinal`: packet sequence number (a gap is a dropped packet) |
| 16 | `ui64Timestamp` |

Packets are 8-byte aligned (`RGX_HWPERF_MAKE_SIZE_FIXED`, `:326-329`) and at
most 3 KB (`:315`).

A HW event (TAKICK ... 3DFINISHED) carries `RGX_HWPERF_HW_DATA` (`:633-669`)
after the header, 60 bytes before the optional counter stream: so about 88 bytes
a packet with no counter blocks. The fields that tie a packet to a kick:
`ui32DMContext` (`:646`, the firmware render context), `ui32WorkTarget`
(`:648`, the render target, i.e. the HWRT data), `ui32ExtJobRef` (`:650`) and
`ui32IntJobRef` (`:652`), which **[knowledge]** the firmware copies from the
client-CCB command header's `ui32ExtJobRef`/`ui32IntJobRef`
(`include/rogue/rgx_fwif_km.h:1395-1402`). Our command headers are zeroed
before they are filled (`render.rs:1131`), so today both are 0; the sketch
writes the kick's sequence number there. `ui32DMCyc`/`ui32KickStartTime`
(`:635-641`) and `ui32KickInfo`/`ui32KickEndTime` (`:661-663`) are for
"Pipeline DMs" only.

A UFO packet carries `RGX_HWPERF_UFO_DATA` (`:959-983`): `eEvType`, the job
refs, `eDM`, then `ui32StreamInfo`-encoded tuples of `{ui32FWAddr, value}`
(check success), `{addr, value, required}` (check fail) or
`{addr, old, new}` (update) (`:940-957`). The UFO addresses are the ones our
command words name, so the geometry and fragment fences of each kick can be
matched by address. A FW event (BG/IRQ) carries `RGX_HWPERF_FW_DATA`
(`:609-617`).

Per kick with the filter above: 4 HW packets, about 4 UFO packets (geometry
check and update, fragment check and update) and a few BG/IRQ packets, about
0.7 KB. 20 frames x 40 kicks: about 0.6 MB.

### The clock and its conversion

`include/rogue/rgx_fwif_km.h:1898-1903`: "On the FW the RGX_CR_TIMER counter
is used to keep track of time; it increments by 1 every 256 GPU clock
ticks". `RGX_CR_TIMER` is register 0x0160 with a 48-bit value
(`hwdefs/rogue/km/rgx_cr_defs_km.h:1655-1661`); our driver already reads it
(`driver/src/pvr_render.c:342`, `pvr_bringup.c:232-244`). At our 800 MHz core
clock (gl_test case 216 divides cycle counters by 800 for microseconds and
multiplies `CR_TIMER` deltas by 256, `gl_test.c:20515-20519`) one tick is
0.32 us, fine enough for a 0.9 ms gap.

**[knowledge]** The firmware writes the raw `CR_TIMER` value into
`ui64Timestamp`, and the DDK's host converts it with the
`RGXFWIF_TIME_CORR` entry the packet's `ui32TimeCorrIndex` names
(`include/rogue/rgx_fwif_km.h:1885-1897`: `ui64OSTimeStamp`,
`ui64CRTimeStamp`, `ui64CRDeltaToOSDeltaKNs`; the array of 256 in
`RGXFWIF_GPU_UTIL_FW`, `:1946`, `:1955-1964`;
`RGXFWIF_GET_DELTA_OSTIME_NS`, `:1928-1929`). The host fills that array
(`rgxtimecorr.c`, not vendored); ours is zeroed (`fwinit.rs:221-222`). Rather
than fill it, our reader makes its own correlation: read the CPU counter
(`cntvct_el0`, `kick_times.rs:125-129`) and `CR_TIMER` back to back before
the frames, and again after, and convert with
`t_cpu = t0_cpu + (cr - cr0) * 256 / core_hz` (the slope checked by the
second pair). The first board run checks the [knowledge] part: if a
`TAKICK` timestamp is within a few ms of a `CR_TIMER` read on the host, it is
raw; if it is near 0 or near `cntvct`, the firmware converts and the reader
changes accordingly.

Caveat: `rgxlayer.rs:82` lists the `SOC_TIMER` feature for our core; the
firmware may use the SoC timer for its deadline scheduling (the runtime
config's SOC clock, `fwinit.rs:202-214`). The header says HWPerf uses
`CR_TIMER`; the same first-run check covers it.

## (c) Reading the buffer from the host

No interrupt is needed. **[knowledge]** The firmware writes each packet at
`WIdx`, then advances `WIdx`; when a packet does not fit before the end, it
sets `WrapCount` to where the data ends and goes on at 0; it does not write
past `RIdx` and counts a packet it cannot place in `ui32HWPerfDropCount`
(`include/rogue/rgx_fwif_km.h:1676-1677`). The DDK reads the buffer from its
MISR on any firmware interrupt; polling the same indices is equivalent.

Correction (issue #30022): the firmware writes past the end. It starts a
packet before the end of the size it is told and finishes it after, then
sets `WrapCount` to where the data ends. On the AM62P a 2097152-byte buffer
showed wrap marks of 2097160, 2097168 and 2097184. The DDK allocates the
buffer one largest packet longer than that size (`RGX_HWPERF_MAX_PACKET_SIZE`,
`RGXHWPerfInitOnDemandL1Buffer` in rgxhwperf_common.c, not vendored). Ours
did not, and the bytes past the end were the first freelist's
`RGXFWIF_FREELIST`, the next object in the heap: its array address read 0.
`fwinit::HWPERF_BUF_PAD` is that pad. The drain still reads a wrapped
stretch only up to the size, so the packet across the end is cut.

The reader, after the measured frames (or at any point):
1. invalidate the 40-byte `RGXFWIF_HWPERFDATA` (`KM::invd`, `km.rs:336-341`)
   and read `WIdx`, `WrapCount`, `DropCount`;
2. invalidate `[RIdx, WIdx)` of the buffer (two ranges after a wrap);
3. walk the packets: check `ui32Sig` (`HWPERF_PACKET_ISVALID`,
   `include/rgx_hwperf_common.h:285-289`), take `ui32Size & 0xFFFF`, check
   `ui32Ordinal` increments by one;
4. do not write `RIdx` back (see below).

Cache handling on the AM62P. The firmware reaches every host-shared object
through its uncached window when `YAKOGL_DRV_GPU_PVR_FW_UNCACHED` is on, the
default (`driver/zephyr/Kconfig:142-159`, `mem.rs:93-112`): the HWPerf data
and buffer are allocated with the same `obj`/`heap_fwaddr` and get the same
treatment, so the firmware's writes reach memory. Our CPU view of the
firmware heap is cacheable (`ccb.rs:324-328`: "Ours reads through the CPU
cache"), so the reader must invalidate before each read, as the FWCCB
consumer does (`ccb.rs:324-330`). The FWCCB showed the trap of writing back:
`read_offset` (ours) and `write_offset` (the firmware's) share a 64-byte
line and `flush` after our write writes back our stale copy of the
firmware's word (`ccb.rs:329-333`). `RIdx`, `WIdx` and `WrapCount` sit in
one 12-byte struct (`include/rogue/rgx_fwif_km.h:1670-1674`), in one line:
writing `RIdx` with a cache flush would write back a stale `WIdx`. The
sketch avoids it by never writing `RIdx` during a capture: a 2 MB buffer
holds a whole case 216 run (a). A long capture (glmark2) would need a
non-temporal 32-bit store of `RIdx` with no flush of the line, or the
firmware's view through route 2; that is for later.

Correction (item pvr-hwperf-ridx): the CPU view is not cached on the AM62P.
`pvr_fw_boot` maps the whole carveout Normal non-cacheable
(`K_MEM_ARM_NORMAL_NC`, `driver/src/pvr_fw_boot.c`, the comment above the
`k_mem_map_phys_bare` call; `pvr-tail-cacheable.md`, "How the carve-out is
mapped"); the `ccb.rs` comment above is older than that map. The
`flush`/`invd` calls stay for a cached fallback that the PowerVR build does
not use. Through the NC map a 32-bit volatile store writes those four bytes
and no others, so `RIdx` is written back safely: see "The read index" below.

## (d) Diff sketch

Off by default; with the knob off, the init words and every code path are
what they are today.

- `driver/zephyr/Kconfig`: `config YAKOGL_DRV_GPU_PVR_HWPERF` (bool, default
  n, depends on `YAKOGL_DRV_GPU_PVR`, "the firmware's HWPerf events into a
  buffer the host reads after a measurement; an instrument") and
  `YAKOGL_DRV_GPU_PVR_HWPERF_BUF_KB` (int, default 2048), beside
  `YAKOGL_DRV_GPU_PVR_KICK_TIMES` (`:198-209`). The Rust side as a
  `pvr-hwperf` feature beside `pvr-kick-times` (`driver/rust/Cargo.toml:63`).
- `driver/rust/src/gpu/pvr/fwif.rs`: the pinned constants of (a) and the
  event types and masks of (b).
- `driver/rust/src/gpu/pvr/fwinit.rs`: a flag `FWINIT_HWPERF` beside
  `FWINIT_PARTIAL_RENDER` (`:52-60`) and `hwperf_buf_size` in `YdPvrFwinit`
  (`:33-47`, and its C twin). In `build`: with the flag, `obj` the buffer
  (4 KiB aligned), write its firmware address into the runtime HWPerf
  config (`:259-261`), the size and filter into the HWPerf data
  (`:249-253`), `INICFG_HWPERF_EN` into `sys_flags` (`:180-183`); keep the
  heap offsets of the data and the buffer in `YdPvrKm` (`km.rs`, its
  layout asserts at `:252`). A host test (as `fwinit.rs:388-404`): knob off,
  the init bytes equal today's; knob on, the five words are set.
- `driver/rust/src/gpu/pvr/hwperf.rs` (new): `drain(k, out)` does (c) and
  returns compact records `{type, ordinal, cr_ts, ext_job_ref, dm, ufo_ev,
  ufo_addr, ufo_value}`; host tests on a buffer laid out by hand (a wrap, a
  bad signature, an ordinal gap). `extern "C" yd_pvr_hwperf_drain`.
- `driver/rust/src/gpu/pvr/render.rs`: write the kick's sequence number into
  `ui32ExtJobRef` of the geometry and fragment command headers (after the
  zeroing at `:1131`). Owned by #325 now: a two-line change to take after it
  releases the file, or skip it and match packets to kicks by order and UFO
  address.
- `driver/src/pvr_fw_boot.c`: `| YD_PVR_FWINIT_HWPERF` under the Kconfig in
  `pvr_fw_build_structs` (`:412-425`); `driver/src/pvr_render.c`:
  `pvr_render_hwperf_drain()` and a `pvr_render_hwperf_clock()` that reads
  `cntvct` and `CR_TIMER` back to back (as `pvr_render_perf_read`,
  `:334-343`).
- `driver/tools/pvrlab/gl_test.c` case 216 (`:20358-20541`): under
  `GL_TEST_PVR` and the knob, take the clock pair before and after the
  frames, drain after, and print per kick, joined on `ext_job_ref` = seq with
  the kick stamps (`kick_times.rs`, needs `YAKOGL_DRV_GPU_PVR_KICK_TIMES`;
  its ring holds 8 kicks, `kick_times.rs:30-31`, so the post times of the
  last 8 kicks of a frame, or a larger ring under the knob):

```
gl_test: case 216 hwperf: <n> packets, <d> dropped, cr0 <x> cntvct0 <y>, slope <ns/tick>
gl_test: case 216 hwperf kick <seq>: post->TA <us>, TA <us>, TA->3D <us>, 3D <us>, 3D->fence <us> (bg <us> after post, ufo fail <k>, csw <k>, pwr <k>)
gl_test: case 216 hwperf: median post->TA <us>, TA <us>, TA->3D <us>, 3D <us>, 3D->fence <us> over <n> kicks
```

where post = `t_posted`; TA = `TAKICK`..`TAFINISHED`; 3D =
`3DKICK`..`3DFINISHED`; 3D->fence = `3DFINISHED` to the UFO `UPDATE` of the
fragment fence (and to the host's first read of it, `t_frag`); bg = the
first `BGSTART` after the post.

## (e) What each reading of the 0.9 ms predicts

The 0.9 ms is between post and the geometry fence (`am62p-slow-terrain.md`,
the kick table and the paragraph after it). Each reading predicts a
different place for it in the per-kick line:

| hypothesis | post->TA | TA | other | decided by |
|---|---|---|---|---|
| H1: firmware take-up of a KCCB command (background task scheduled late, the cost candidate 4 of `am62p-slow-terrain.md` would amortise) | ~0.9 ms | small (~0.2 ms) | `bg` ~0.9 ms after post, `BGSTART`->`TAKICK` small | median post->TA >= 0.7 ms with `bg` within 0.1 ms of it |
| H2: the kick waits for a fence (a geometry fence check on an earlier kick's fragment UFO, e.g. the frame-set or HWRT reuse) | ~0.9 ms | small | UFO `CHECK_FAIL` on the kick's geometry CCB, then `CHECK_SUCCESS` right after the previous kick's fragment `UPDATE` | ufo fail >= 1 a kick; `TAKICK(N)` within ~50 us of `3DFINISHED(N-1)` |
| H3: the firmware serialises TA of kick N behind 3D of kick N-1 (no overlap, same render context) | ~ previous kick's 3D left | small | no UFO fail; `TAKICK(N)` after `3DFINISHED(N-1)` | TA->3D gaps small and `TAKICK(N) - 3DFINISHED(N-1)` < 50 us on every kick |
| H4: the TA itself is long (region headers or PM setup of a level-1-sized target, `am62p-slow-terrain.md` first row) | small | ~0.9 ms | perf counters' TA busy should then be high too | median TA >= 0.7 ms |
| H5: context store (CSW) around kicks, the medium profile (`fwinit.rs:180`) | grows by the CSW time | - | `CSW_START`/`FINISHED` per kick | csw >= 1 a kick with a duration near 0.9 ms |
| H6: a power transition between kicks (APM latency 5 ms, `driver/zephyr/Kconfig:26-35`) | power-up time | - | `PWR_CHG`/`GPU_STATE_CHG` between kicks | pwr >= 1 a kick; unlikely with kicks 1.1 ms apart and a 5 ms latency |
| H7: the fence write is late (3D done, the UFO written late or seen late by the host) | small | small | 3D->fence ~0.9 ms | median 3D->fence >= 0.7 ms (this would sit after, not before, the geometry fence: a check of the attribution itself) |

The board record values that decide: the median line's five numbers, the
counts in parentheses, and `dropped` 0 (else the medians are of a sample).
The sum post->TA + TA + TA->3D + 3D + 3D->fence over a frame should come
back to case 216's own `ms a frame` (`gl_test.c:20506-20514`) less the
host's share, within the 0.32 us tick: if it does not, the join of packets to
kicks is wrong.

## (f) Risks

- **Firmware support.** The comment at `fwinit.rs:246-248` shows the
  firmware reads the filter and emits a boot packet, so the producer is
  built in. Whether it honours a filter set before boot (route 1) or only
  `HWPERF_UPDATE_CONFIG` (route 2) is **[knowledge]**-level: the DDK sets
  both at init in its server (`RGXSetupFwOsInit`, not vendored). First
  board step: boot with the knob, look for the boot packet (a `FWACT`
  `FEATURES` event, `include/rgx_hwperf_common.h:1101`, is likely) at
  `WIdx` > 0 with no gl_test work.
- **Firmware fault.** A filter with no buffer faults at boot
  (`fwinit.rs:246-248`); the init must write the buffer address and size
  before the filter, and the knob off must leave all three 0.
- **Layout.** The struct offsets are pinned by the gate once in `fwif.rs`
  (a); the packet structs are only read by the host, from the DDK 25.2
  headers that match our firmware (`UPSTREAM`).
- **Buffer size.** 2 MB for one case 216 run (a); a full glmark2 run needs
  `RIdx` handling (c). A full buffer drops packets (`DropCount`, the ordinal
  gaps), it does not stop the GPU.
- **Cost of HWPerf itself.** Each packet is a firmware write of about 90
  bytes to uncached memory plus its bookkeeping; with about 10 packets a
  kick, a few microseconds a kick are plausible (**[knowledge]**, no figure
  in the tree). Measured, not assumed: case 216's `ms a frame` with the
  knob on against off, same image; more than ~2% (about 0.9 ms a frame of
  46) means the probe moves what it measures, and route 2 with a narrower
  filter (HW kick/finish and UFO only) is the fallback.
- **The clock.** Raw `CR_TIMER` against the firmware converting, and
  `CR_TIMER` against `SOC_TIMER` (b): the first-run check decides it before
  any number is read.
- **Our cache and the shared line.** (c): `RIdx` is written by one 32-bit
  store through the Normal-NC map, with no clean of the line; the HWPerf knob
  does not build without that map (the read index, below).

## Not done here

No code, no board run (contract of item pvr-hwperf-study, plan #329).

## The enable (item pvr-hwperf-enable, plan #329)

The enable half of (d) is in, off by default, route 1; no board run yet.

- `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF` (bool, default n) and
  `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF_BUF_KB` (default **1024**, range
  64-2048; not the DDK's 2048: only 4 MiB of the main region is backed,
  `PVR_FW_HEAP_MAIN_PHYS`, and the init already uses 0xd8d28 of it). A
  buffer that does not fit is refused at boot ("HWPerf stays off").
- No `pvr-hwperf` cargo feature at this item: the Rust side of the enable
  acts on the run-time flag `fwinit::FWINIT_HWPERF` that `pvr_fw_boot.c`
  sets under the Kconfig, so its host tests need no feature set. (The
  feature came later, for the kicks' post times,
  `kick_times::post_recorded`.)
- `fwinit::build` with the flag: `INICFG_HWPERF_EN`, the size and
  `hwperf::PROBE_FILTER` (0x0303_0708_0FFB_FFFE, pinned to the DDK mask
  expression of (b)) in the HWPerf data, the buffer (page aligned, the
  last object) in the runtime HWPerf configuration. The new offsets are
  `fwif.rs` pins.
- The drain: `hwperf::drain(k, from, out)` finds the buffer through the OS
  init, reads `[from, WIdx)` (two ranges past a wrap mark), then writes
  `RIdx` = `WIdx` (the read index, below). `pvr_fw_hwperf_drain()` (C,
  under the Kconfig) prints the
  record lines and keeps `WIdx` as the next `from`, so a call before a
  scene and one after it give that scene's figures:

```
pvr-hwperf: from=<b> widx=<b> wrap=<b> size=<b> fw_drops=<n> packets=<n> dropped=<n> other=<n> tasks=<n> unmatched=<n> open=<n> overflow=<n> span_ticks=<t> span_ns=<ns> busy_ticks=<t> busy_ns=<ns> busy_open_ns=<ns> busy_cut=<n> err=None
pvr-hwperf lane=ta tasks=<n> gpu_ticks=<t> gpu_ns=<ns> k2s_n=<n> k2s_ticks=<t> k2s_ns=<ns> k2s_ref_n=<n> k2s_fb_n=<n>
pvr-hwperf lane=3d tasks=<n> gpu_ticks=<t> gpu_ns=<ns> k2s_n=<n> k2s_ticks=<t> k2s_ns=<ns> k2s_ref_n=<n> k2s_fb_n=<n>
```

  `k2s` is kick to start. With a join (below) it is measured from the
  task's own kick; the tasks that had none use the old mark, the last
  `FW_BGSTART` before the start. `k2s_ref_n` counts the tasks joined to
  their own kick, `k2s_fb_n` those on the old mark (`k2s_n` is their sum;
  the two new fields are at the end of the line, `decode.py` ignores them).
  The `busy_` fields of the totals line are in "The GPU's busy time" below.
  The ns assume raw `CR_TIMER` stamps at 800 MHz, which the first
  board run checks (clock, above); the ticks are printed raw for that.
- Host tests (`driver/rust/src/gpu/pvr/fwinit.rs`): with the flag clear
  the whole carveout hashes as before the change; with it, exactly five
  words change; the drain over a hand-written buffer.

Left when this item landed (done since): a caller (gl_test case 216 or the
glmark2 sample), the `ui32ExtJobRef` write in `render.rs`, and the board
run.

## Kick to start from the task's own kick (item pvr-hwperf-k2s-jobref, plan #329)

The `am62p-hwperf-board` session found the old mark wrong: the last
`FW_BGSTART` before a start is whichever background task ran last, not the
post of that task's kick, so with kicks queued behind one another it is
too late by the whole queue time. Each TA and 3D start packet carries
`ui32ExtJobRef`, which `render.rs` writes as the kick's `seq`
(item pvr-hwperf-jobref), and `kick_times::posted` stamps the post time per
`seq`.

- `kick_times::PostRing` keeps `(seq, cntvct at post)` for the last
  `POST_RING` (64, item pvr-hwperf-ring-depth; was `KT_RING` 8, which still
  sizes the stamp ring; 1 KiB a render, mirrored as `YD_PVR_POST_RING`) kicks beyond their completion (the stamp ring is cleared
  then). `get(seq)` is `None` for ref 0, an unknown kick or one whose slot
  a later kick took (a ring overrun).
- `hwperf::ClockPair` is the pair of readings of the clock section above
  (`cntvct_el0` and `cntfrq_el0`, `CR_TIMER` and the core clock, read back to
  back); `cpu_to_cr` puts a post time on the packets' clock:
  `cr + (cpu - cpu0) * core_hz / (256 * cpu_hz)`.
- `hwperf::summarize_with(buf, out, Some(&Join { clock, posted }))` (and
  `drain_with`) measures `start - post` for each task. Without a post time
  (ref 0, the ring overwrote it, no join) the task falls back to the old
  mark and counts in `k2s_fb_n`. A post time after the start (a wrong clock
  pair, a stale ref) also falls back, and `Summary::k2s_neg_n` counts it, so
  a bad clock shows up and is not hidden. `Task::k2s()` says which source a
  task used (`K2s::Ref` / `K2s::Fallback`).
- `summarize` and `drain` are the join-less forms, so the board call
  `pvr_fw_hwperf_drain` -> `yd_pvr_hwperf_drain` prints `k2s_ref_n=0` and
  every task in `k2s_fb_n`. **Not wired at this item** (since wired as
  `pvr_fw_hwperf_drain_join`, "The post time on the kick lines"): the
  drain's C entry had no
  `YdPvrRender` (where the post times and the clock pair would come from),
  and a persistent `PostRing` field would change the `yd_pvr_kick_times`
  layout mirrored in `yakogl_drivers.h`; both are outside this item (its
  successor `am62p-hwperf-board2` or a wiring item decides).
- Host tests (`hwperf.rs`): `clock_pair_converts_cpu_to_cr`,
  `k2s_joins_each_task_to_its_own_kick` (a kick posted long before its
  take-up: 530 ticks joined against 30 by the old mark),
  `k2s_missing_ref_falls_back_and_is_counted` (unknown post and ref 0),
  `k2s_post_after_start_falls_back` and
  `k2s_ring_overrun_loses_only_the_old_kicks` (11 kicks through the ring of 8).

## The read index (item pvr-hwperf-ridx, plan #329)

Before this item the drain never wrote `ui32HWPerfRIdx`. With `RIdx` at 0
the firmware filled the 1 MiB buffer once and then counted every later
packet in `fw_drops`: a whole glmark2 run could not be captured, only a
first stretch the size of the buffer.

Now `hwperf::drain` ends with `store_ridx`: a full barrier (the packet
reads are done before the firmware may overwrite them), one 32-bit volatile
store of the write index reached into `RIdx` (`wr32`, the route the
FWCCB's `read_offset` takes), a second barrier, and no `flush` or `invd` of
the line. The store is safe against the firmware's `WIdx` and `WrapCount`
in the same line because the CPU view is Normal non-cacheable (the
correction in (c)): the store writes four bytes to memory and nothing else,
and no line of ours exists to be written back. A cached view would make any
CPU store unsafe (an eviction writes the whole line back), which no cache
operation of ours can avoid. So `pvr_fw_boot.c` refuses to build
`CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF` without `K_MEM_ARM_NORMAL_NC` (an
`#error` beside `pvr_fw_hwperf_drain`). A write index past the buffer
leaves `RIdx` as it is. With HWPerf off (`FWINIT_HWPERF` clear, a size of 0)
the drain returns before any read or write, and with the Kconfig off nothing
calls it.

Do long runs still drop packets? **Not when the caller drains often enough;
otherwise they do.** The firmware drops a packet only when the packets since
the last drain would reach `RIdx`, that is when one stretch between two
drains holds about 1 MiB of packets (about 12 000 packets of 88 bytes).
A scene drained before and after (the C caller's pattern) must stay under
that. A whole glmark2 run in one stretch still drops. `fw_drops` in the
record line counts the drops, and `dropped` counts the ordinal gaps seen.
The firmware reads `RIdx` from memory on its own: it needs no doorbell or
KCCB command. With `YAKOGL_DRV_GPU_PVR_FW_UNCACHED` off it reads `RIdx`
through its cached window and may see an older value: then it sees less free
space and drops sooner, but never overwrites unread packets. At this item
it was measured on the host only, with no board run.

Host tests (`driver/rust/src/gpu/pvr/hwperf.rs`, over a fake heap whose
producer writes, wraps and drops as (c) says):
`drain_writes_read_index_back` (after a drain `RIdx` = the `WIdx` reached,
`WIdx` and `DropCount` untouched, no flush, two fences);
`wrapped_buffer_drains_in_order_without_loss` (60 stretches over a
4 088-byte buffer with the wrap mark below its end, at least 10 wraps; every
task comes out once and in order, `fw_drops` 0; the same producer without
the read index drops); `hwperf_off_writes_nothing`. The drain test in
`fwinit.rs` now expects `RIdx` at the write index.

Fix: the reader's minimum hardware-data size is 56 bytes
(`MIN_HW_DATA_SIZE`, `RGX_HWPERF_HW_DATA` up to `ui32KickEndTime`,
`rgx_hwperf_common.h:636-667`), not 60. The firmware's TA/3D packets on the
AM62P board (session am62p-hwperf-board) carry 56 bytes of hardware data,
so every drain reported `tasks=0`. `hw_data_of_56_bytes_counts_as_a_task`
pins it (a 56-byte packet pair is one task; 48 bytes is still `BadSize`).
Follows 064010026; host-tested only.

## Board run with the fixed reader (item am62p-hwperf-board2, plan #329, 2026-12-03)

Ran on the Verdin AM62P (`target:am62p`, `target:am62p-console`). Both images
are built from origin/main **`f47c42e55`**, which carries `pvr-hwperf-minsize`
(`4af7c8b3b`), `pvr-hwperf-k2s-jobref` (`9cb847be9`) and the board wiring of
the join (`50ce27e91`, `65dff3f2e`). Both are the gl_test sample with
`CONFIG_GL_TEST_CASES="216"`, and the firmware header comes from `PVR_FW_BLOB`
(not committed). No repository file changed for the run.

| image | built as | sha256 (16) | build line |
|---|---|---|---|
| A, knob off | `tools/cts/common-images.sh --cases '216' am62p tools/cts/common-tree.txt <dir> GT` | `14d4596a4af074fc` | `sample: build tree=f47c42e55 table=6c5b8a70` |
| H, knob on | the same west line plus `-DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (buffer default 1024 KiB) | `9ea7458de505a535` | `tree=f47c42e55` |

Both images ran through `BOARD_BOOT=uboot-mmc tools/board.sh am62p run`, with
`BOARD_UART` set to the leased console bridge (rfc2217). This time board.sh
read the console itself: no MCP client was holding the bridge. The records
are on the run host only (`records/` is gitignored):

- A1, `records/am62p/hw2-A1/20261203-0541-zephyr-14d4596a/`:
  `board.sh am62p zephyr rc=4 verdict=no_linux boot=uboot-mmc row boot_verdict=no_linux result=none resets=0 record=absent back_after=426s`.
  The case ran to its end (`gl_test: all: 0 of 1 cases failed`,
  `gl_test: OK (rc=0)`, `GPU recoveries 0 (HWR counter 0)`). `no_linux` is the
  console capture's, not the image's: after the reset the capture stops at
  U-Boot's `Net:` line and resumes 6.5 minutes later at `Hit any key to stop`.
  The board came back over ssh (`back_after=426s`) and the staged image was
  removed.
- H1, `records/am62p/hw2-H1/20261203-0548-zephyr-9ea7458d/`:
  `board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=65s`.

| run | ms a frame | wall (CR_TIMER) us a frame | kicks a frame | reposts | TA / 3D / TA\|3D busy us | case 216 |
|---|---|---|---|---|---|---|
| A1 (off) | **44.20** | 44229 | 40.00 | 0 | 653 / 7462 / 7923 | PASS |
| H1 (on) | **50.05** | 50026 | 40.00 | 0 | 657 / 7460 / 7918 | PASS |

**The knob's own cost** is +5.85 ms a frame (0.146 ms a kick, +13 %). That
agrees with the first session (+5.80 ms). Kicks, reposts and busy counters
are equal on both images, so HWPerf leaves the GPU's work alone and
lengthens the time between kicks. The knob-on figures below therefore serve for
ratios only, not for the knob-off frame's budget.

### The measured drain (H1)

```text
pvr-hwperf: from=36880 widx=852512 wrap=0 size=1048576 fw_drops=0 packets=12965 dropped=0 other=688 tasks=1600 unmatched=0 open=0 overflow=0 span_ticks=2835884 span_ns=907482880 err=None
pvr-hwperf lane=ta tasks=800 gpu_ticks=200861 gpu_ns=64275520 k2s_n=800 k2s_ticks=6095927 k2s_ns=1950696640 k2s_ref_n=8 k2s_fb_n=792
pvr-hwperf lane=3d tasks=800 gpu_ticks=615366 gpu_ns=196917120 k2s_n=800 k2s_ticks=5009822 k2s_ns=1603143040 k2s_ref_n=8 k2s_fb_n=792
pvr-hwperf-k2s: source=mixed ref_n=16 fb_n=1584 neg_n=0 k2s_ns=3553839680 clock_cpu_hz=200000000 clock_core_hz=800000000
```

- **The reader works on main.** `tasks=1600` is 800 TA and 800 3D, equal to
  the 800 kicks (`per frame: 40.00 kicks (800 over 20 frames)`). The drain has
  `fw_drops=0`, `dropped=0`, `err=None`, `unmatched=0`, `open=0` and no wrap. No
  `3dspm` lane appears, so there is no partial render. The begin drain (the
  start mark) has `tasks=52`, `err=None`. `tools/pvr-hwperf/decode.py` on the
  console prints the same means.
- **Per-kick GPU time (HWPerf start-to-finish brackets, at 320 ns a tick):**
  TA **80.3 us**, 3D **246.1 us**, 0.326 ms together. That is 29.5 % of the
  knob-off kick (44.20 / 40 = 1.105 ms). Scaled by the stamp ratio below
  (x1.103) it is 0.360 ms (32.6 %).
- **Kick-to-start from each kick's own post: not measured.** Only 16 of the
  1600 tasks were joined (`ref_n=16`, 8 a lane, `neg_n=0`). The render's post
  ring then held 8 kicks (`KT_RING`, `driver/rust/src/gpu/pvr/kick_times.rs:31`),
  and the join runs once at the end of 800 kicks, so only the last 8 kicks
  still have their post time. The joined values are not printed apart: the
  per-task lines showed only the first 32 tasks (the drain of that time), which
  all fell back, and the lane sums mix
  both kinds. The lane `k2s_ns` means (2.44 ms TA, 2.00 ms 3D) are therefore
  still the background-stamp figure, which is not per kick (as in the first
  session).
- **What the per-task lines showed instead.** The 32 printed tasks are seq 27
  to 42, all `src=fb`. Their k2s is measured from the last `FW_BGSTART`. That mark
  resets when a group of kicks starts (seq 27, 31, 32, 37), so inside a group the
  differences between starts are valid in stamp units. Inside the chains seq 32-36
  and 37-42, consecutive 3D starts are **0.46 to 0.51 ms** apart (one pair is
  0.15 ms). A level kick's GPU time there is TA about 55 us and 3D 60 to 110 us.
  Each 3D starts **0.21 ms** after its own TA starts, which is about 0.155 ms
  after the TA ends. The next kick's TA starts **0.15 to 0.21 ms** after the
  previous 3D ends. So a queued level kick in a chain costs about 0.47 ms:
  roughly 0.12 to 0.17 ms on the GPU and 0.30 to 0.36 ms of GPU idle between
  TA-end and 3D-start and between 3D-end and the next TA.
  The rest of the frame's 1.25 ms a kick (knob on) falls between groups,
  where the mark resets, so the GPU went idle there. Over the whole stretch the
  GPU's TA and 3D brackets add to 261 ms of a 907 ms span (at most 29 % busy,
  in stamp units).

### Clock

- **CR_TIMER is 800 MHz / 256: confirmed against the ARM timer (cntvct).** At
  boot, `GPU core clock measured: 800 MHz (CR_TIMER 31252 ticks in 10 ms)`.
  The case's CR_TIMER wall (us a frame) agrees with its ARM-timer ms within 0.07 %
  on both runs (44229 us against 44.20 ms, 50026 us against 50.05 ms).
  The join's clock pair reads `cntfrq` 200 MHz and core 800 MHz, and has
  `neg_n=0` on its 16 tasks.
- **The HWPerf packet stamp does not run at CR_TIMER's rate.** `span_ticks`
  2835884 (907.48 ms at 320 ns) covers 20 timed frames of 50.026 ms CR_TIMER
  wall, 1000.52 ms, a ratio of **0.907** (0.902 in the first session). The
  stamp therefore counts about 2.83 MHz, not 3.125 MHz, or the span leaves out
  about 93 ms at its ends, which the frame loop does not account for. The 800 MHz is
  right for CR_TIMER and does not settle the packet stamp's unit, which stays
  open. Every HWPerf ns figure above is given at 320 ns a tick. Scaled by
  1000.52 / 907.48 = 1.103, the ratios between figures do not change.

### Answer: is the ~1.1 to 1.8 ms a mip kick GPU time or the wait before start?

**Mostly the wait before start.** In case 216, the stand-in for terrain's mip
chains, the GPU executes 0.33 ms (0.36 scaled) of a 1.105 ms knob-off kick.
Inside a chain about 0.3 ms a kick is GPU idle between the firmware's
TA-to-3D and 3D-to-next-TA hand-offs. The remainder (about 0.6 ms a kick on
average) is GPU idle between groups of kicks, where the host posts or waits.
Terrain itself was not run with HWPerf (its ~1.8 ms a kick in the frame,
`am62p-slow-terrain.md`). A kick's own post-to-start time still needs the
join over every kick (see "Left").

### Left

- Make the join cover every kick: a post ring of at least the stretch's kicks
  (800 for case 216), or a join drain after every frame (40 kicks, so a ring of 64).
  Also print the joined tasks (`src=ref`) apart from the fallen-back ones.
  Then `k2s_ref_n` would read 800 a lane, and kick-to-start would be per kick.
- The packet stamp's unit (ratio 0.907 against CR_TIMER).

## Board run with every kick joined (item am62p-hwperf-board3, plan #329, 2026-12-03)

Ran on the Verdin AM62P (`target:am62p`, `target:am62p-console`). Both images
are built from origin/main **`f1792efde`**, which carries the board join
(`pvr-hwperf-k2s-wire`, `50ce27e91` and `65dff3f2e`) and the 64-kick post ring
with one drain a frame in case 216 (`pvr-hwperf-ring-depth`, `4eb808c7d`).
Both are the gl_test sample with `CONFIG_GL_TEST_CASES="216"`; the firmware
header came from `PVR_FW_BLOB` (not committed). No repository file changed
for the run.

| image | built as | sha256 (16) | build line |
|---|---|---|---|
| A, knob off | `tools/cts/common-images.sh --cases '216' am62p tools/cts/common-tree.txt <dir> GT` | `91025a04ab5f9b7e` | `sample: build tree=f1792efde table=6c5b8a70` |
| H, knob on | the same west line plus `-DCONFIG_YAKOGL_DRV_GPU_PVR_HWPERF=y` (buffer default 1024 KiB) | `1aa65e06930dde33` | `tree=f1792efde` |

Both ran through `BOARD_BOOT=uboot-mmc tools/board.sh am62p run` with
`BOARD_UART` set to the leased console bridge (rfc2217; board.sh read the
console itself). The records are on the run host only (`records/` is
gitignored):

- A1, `records/am62p/hw3-A1/20261203-1225-zephyr-91025a04/`:
  `board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=69s`
- H1, `records/am62p/hw3-H1/20261203-1227-zephyr-1aa65e06/`:
  `board.sh am62p zephyr rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=83s`

| run | ms a frame | kicks a frame | reposts | TA / 3D / TA\|3D busy us | case 216 |
|---|---|---|---|---|---|
| A1 (off) | **44.15** | 40.00 | 0 | 655 / 7459 / 7915 | PASS |
| H1 (on) | **50.00** | 40.00 | 0 | 658 / 7457 / 7916 | PASS |

**The knob costs +5.85 ms a frame** (0.146 ms a kick), the same as
board2 (+5.85) and the first session (+5.80). Kicks, reposts and busy
counters are equal on both images. The case takes the drains' own time out of
its `ms a frame` (`drain_ms`, `gl_test.c`), but not out of the CR_TIMER
`wall` figure: H1 prints `wall 301446 us`, which holds the ~250 ms of console
print of each drain, so on H only `ms a frame` is the frame.

### The drains (H1)

21 drains in the `pvr-hwperf-case216` block: the begin mark (`tasks=52`,
fallback source, not measured) and **one a frame for the 20 measured
frames**. Each of the 20 has `tasks=80` (40 TA, 40 3D = the frame's 40
kicks), `fw_drops=0`, `dropped=0`, `unmatched=0`, `open=0`, `err=None`, and
`pvr-hwperf-k2s: source=own-kick ref_n=80 fb_n=0 neg_n=0` (clock pair
`cntfrq` 200 MHz, core 800 MHz). **Every one of the 1600 measured tasks is
timed from its own kick's post** (`k2s_ref_n` 800 a lane, `k2s_fb_n` 0); the
640 per-kick lines printed are all `src=ref`. The ring fix did what it was
for. `tools/pvr-hwperf/decode.py` on the console gives the lane tables;
summed over the 20 drains:

| lane | tasks | GPU us a kick | kick-to-start us a kick (own post) | GPU ms a frame |
|---|---|---|---|---|
| ta | 800 | **80.2** | **1099.3** | 3.21 |
| 3d | 800 | **246.5** | **1696.6** | 9.86 |

### Per kick of the chain (H1, the per-kick lines)

`drain_log_with` of that commit printed only the first 32 tasks of each drain
(`KICK_LINES` was 32), so these lines cover
the first 16 kicks of each frame: the render into A (800x600) and A's chain
(levels 1 to 9), the render into B (256x256) and B's levels 1 to 5. Means over
the 20 frames, us; *gap* is TA end to 3D start of the same kick
(3D k2s - TA k2s - TA GPU); *end* is post to 3D end:

| pos | kick | TA k2s | TA GPU | gap | 3D k2s | 3D GPU | end |
|---|---|---|---|---|---|---|---|
| 0 | render A 800x600 | **129** | 89 | 156 | 374 | 1213 | 1587 |
| 1 | A level 1 | 473 | 93 | 987 | 1553 | 568 | 2121 |
| 2 | A level 2 | 695 | 83 | 1304 | 2082 | 179 | 2261 |
| 3 | A level 3 | 947 | 67 | 1207 | 2221 | 137 | 2358 |
| 4 | A level 4 | 743 | 230 | 227 | 1200 | 68 | 1268 |
| 5 | A level 5 | 833 | 56 | 155 | 1045 | 103 | 1148 |
| 6 | A level 6 | 982 | 56 | 156 | 1193 | 60 | 1254 |
| 7 | A level 7 | 1201 | 57 | 157 | 1414 | 103 | 1517 |
| 8 | A level 8 | 1442 | 55 | 155 | 1652 | 60 | 1712 |
| 9 | A level 9 | 1367 | 56 | 155 | 1578 | 98 | 1676 |
| 10 | render B 256x256 | 1232 | 56 | 156 | 1444 | 363 | 1807 |
| 11 | B level 1 | 1225 | 68 | 219 | 1513 | 137 | 1650 |
| 12 | B level 2 | 1407 | 55 | 155 | 1617 | 68 | 1686 |
| 13 | B level 3 | 1399 | 55 | 155 | 1610 | 61 | 1671 |
| 14 | B level 4 | 1172 | 56 | 155 | 1383 | 60 | 1443 |
| 15 | B level 5 | 1343 | 56 | 155 | 1554 | 60 | 1614 |

The figures repeat from frame to frame: the 3D k2s of a position spans
under 0.1 ms over the 20 frames, except the render into B and B's level 1
and 2 (0.34 to 1.6 ms), the only positions whose queue differs between frames.

- **Idle-GPU take-up: 129 us.** The first kick of the frame (after the
  glFinish and the drain, so an idle GPU) starts its TA 129 us after its post,
  in every frame. That is the firmware's own latency from the KCCB post to the
  TA start, the floor the case-219 pair suggested (120 to 140 us post to
  geometry).
- **TA-to-3D hand-off: 155 us.** In 13 of the 16 positions the 3D starts
  155 to 157 us after its own TA ends. That is firmware time on every kick
  whose 3D lane is free. In positions 1 to 3 the 3D waits 1.0 to 1.3 ms
  instead: the 3D lane is still busy with the 800x600 render (1.21 ms) and
  level 1 (0.57 ms).
- **GPU time of a small level** (positions 5 to 9 and 12 to 15): TA 55 us,
  3D 60 to 100 us. The large kicks are the renders (A 1.21 ms, B 0.36 ms of
  3D) and level 1 (0.57 ms).
- **Queue.** Past position 0 every kick waits 0.5 to 1.4 ms between its post
  and its TA start: earlier kicks of the chain hold it. The wait does not grow
  along the chain from level 5 on (0.8 to 1.4 ms, two or three kicks ahead),
  so in a chain the CPU posts about as fast as the GPU side takes them. A kick
  ends 1.94 ms after its post on average (the lane means). By Little's law,
  40 kicks in 50.0 ms at 1.94 ms each is **1.55 kicks in flight** on average.

### Answer: the split of a mip kick

Per kick of case 216 (knob on 1.25 ms a kick, knob off 1.10 ms):

| part | us a kick | how it was read |
|---|---|---|
| GPU execution | **327** on average (TA 80 + 3D 247); a small level 115 to 155 | HWPerf start-to-finish brackets, all 1600 tasks |
| firmware latency on the kick's own path | **129** post to TA start on an idle GPU; **155** TA end to 3D start on every kick | per-kick lines, own-post join |
| wait in the queue behind earlier kicks | 1099 (TA) / 1697 (3D) post to start, mean | own-post join; overlaps other kicks' execution, so it is latency, not price |
| CPU submission and other CPU time | not measured by itself (the log has post to start, not post to post); **at least 0.56 ms a kick** with the knob on, from the frame less the GPU side below | bound |

The bound: if every kick ran its TA, the 155 us hand-off and its 3D one after
another, with the 3D-to-next-TA hand-off of 150 to 210 us that board2 read from
stamp differences, the GPU side would be busy at most
40 x (0.080 + 0.155 + 0.247 + 0.21) = 27.7 ms of the 50.0 ms frame. At least
22.3 ms a frame (0.56 ms a kick) has no kick on the GPU side, and the
frame's first kick sees an idle GPU (129 us). **So the ~1.1 to 1.25 ms of a
case-216 kick (knob on) is about a quarter GPU execution (0.33 ms, 26 %),
under a third firmware latency (0.155 ms TA-to-3D hand-off on every kick plus
0.15 to 0.21 ms to the next TA, 0.13 ms on an idle GPU; about 0.37 ms, 30 %),
and at least 45 % CPU time between posts (0.56 ms or more).**
The queue (1.1 to 1.7 ms a kick from post to start) lengthens the latency of
each kick, but most of it overlaps other kicks. Terrain's ~1.8 ms a kick
(`am62p-slow-terrain.md`) was not run with HWPerf; case 216 has the same
chains, not terrain's other passes.

### Left

- **The CPU's share in time, not as a bound.** The per-kick lines of that
  time lacked the post-to-post interval: print each kick's post time (cntvct, relative to the
  drain's first kick) beside `k2s_ns`. Then the CPU submission time of each
  kick and the GPU's idle stretches are read directly, and the bound above
  becomes a figure.
- **The 3D-to-next-TA hand-off** is still from board2's stamp differences.
  With post times printed it can be read per kick: next TA start less this
  3D end.
- `KICK_LINES` (32 at that commit) showed only the first 16 kicks of each
  frame; the C and second A chains and the window kick were in the lane
  totals only.
- `decode.py` of that time read neither `k2s_ref_n` / `k2s_fb_n` nor the
  `pvr-hwperf-k2s:` and `pvr-hwperf kick` lines; the table above came from
  those lines by hand.
- The packet stamp's unit (ratio 0.907 against CR_TIMER, board2): not
  checked again here; the per-frame drain spans (about 274 ms) cover the
  previous drain's console print as well, so they cannot check it.

## The post time on the kick lines (item hwperf-post-times-r, plan #518)

The first two items of "Left" above are what `am62p-slow-terrain.md` ("Open")
needs: each kick's post time beside its firmware stamps. The line has carried
it since `a0eed8023`:

```
pvr-hwperf kick seq=<n> lane=<name> src=<ref|fb|none> k2s_ns=<ns> gpu_ns=<ns> post_ns=<ns|none> start_ns=<ns> end_ns=<ns>
```

(`start_ns` and `end_ns` came later: "The GPU's busy time" below.)

- **Where the time is taken.** `kick_times::post_recorded` (the hook
  `render.rs` calls at the end of `submit`, after the kick command is on the
  KCCB and after the kick-times hook `kick_times::posted`) reads `cntvct_el0`
  and stores it per `seq` in the render's `PostRing`. Nothing else in the
  kick path changes; the hook does nothing without the `pvr-hwperf` feature
  (`CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF`). With `pvr-kick-times` on as well,
  `posted` runs first and reads the fences once, so the recorded time is
  that much after the post itself.
- **How it reaches the firmware's clock.** The firmware's own correlation
  table (`RGXFWIF_TIME_CORR`, "The clock and its conversion") is not used:
  the host side of it is the DDK's `rgxtimecorr.c`, which we do not have, and
  ours is zeroed. The drain's caller reads `cntvct_el0` and `RGX_CR_TIMER`
  back to back and passes the pair (`yd_pvr_hwperf_drain_join`,
  `hwperf::ClockPair`); `cpu_to_cr` turns the post's counter value into
  `CR_TIMER` ticks, and the line prints it in ns like the other `*_ns`
  fields. `post_ns=none` means the ring no longer had the kick (`seq` 0, or
  more than `POST_RING` kicks since).
- **The field was added at the end of the line**, so a reader of the older
  format still reads the line, and `tools/pvr-hwperf/decode.py` skips kick
  lines that lack it (logs from before the field). Later fields
  (`start_ns`, `end_ns`) go after it for the same reason.

`decode.py` prints one row a kick from these lines (the `ta` and `3d` lines
of one `seq`), and a summary of each column:

| column | from | clocks |
|---|---|---|
| post-to-post | `post_ns` of `seq` less `post_ns` of `seq - 1` | CPU only |
| post to geometry start | the `ta` line's `k2s_ns`, `src=ref` | CPU post, firmware start |
| geometry end to fragment start | `3d` `k2s_ns` less `ta` `k2s_ns` less `ta` `gpu_ns`, both `src=ref` | firmware only (the post cancels) |

Limits a reader has to keep in mind:

- **Post-to-post is CPU time whatever the packet stamp's unit is.** Both
  posts go through the same pair, so the difference is the counter
  difference rounded to a `CR_TIMER` tick. It is the host's time from one
  post to the next: its own submission work plus any wait it did in between.
- **Post to geometry start mixes the two clocks.** It is right as far as the
  packet stamp is raw `CR_TIMER`. The board2 session ("Clock") found the
  stamps' span short of `CR_TIMER`'s wall and left the unit open. If the
  stamp runs at another rate, this interval is off by that rate times the
  time since the stamp's zero, the same for neighbouring kicks: differences
  between kicks stay good, the absolute value does not. `neg_n` on the
  `pvr-hwperf-k2s:` line counts the posts that came out after their start,
  the sign a wrong pair leaves.
- **Geometry end to fragment start has no post in it** (it cancels), so it
  is as good as the stamps themselves and only scales with their unit.
- A joined drain prints a line for every task whose start and finish it
  read, in finish order. A kick whose neighbour (`seq - 1`) has no line
  with a post time in the same drain has no post-to-post: `decode.py`
  prints `-` for it and leaves it out of the mean ("What limits a drain").
- The line holds no raw `cntvct` value and no raw start stamp. A reader who
  wants to redo the conversion with another rate for the packet stamp needs
  both; that is a change to the line (two more fields at its end), not done
  here. (`start_ns` is relative to the drain's first packet, not the raw
  stamp.)

## The GPU's busy time (issue #29216)

A window's swap now waits only for its own previous frame, so two jobs can
run on the GPU at once: an application's TA beside its UI's 3D, for
example. The lane lines' `gpu_ns` then count the shared time once on each
lane, and their sum can no longer tell more GPU work from overlap. The drain
prints the GPU's busy time beside them:

```
pvr-hwperf: ... span_ticks=<t> span_ns=<ns> busy_ticks=<t> busy_ns=<ns> busy_open_ns=<ns> busy_cut=<n> err=None
pvr-hwperf kick ... post_ns=<ns|none> start_ns=<ns> end_ns=<ns>
```

- **`busy_ticks`, `busy_ns`**: the time at least one task ran, on any lane:
  the union of every task's [start, finish] in the drained window
  (`Summary::busy_ticks`). The lane sum less the busy time (of the finished
  tasks, below) is the time counted on two lanes or more. The fields stand
  before `err=`, which stays last because its value has spaces; every field
  before them is as it was.
- **A task still running at the drain** (`open=` above 0) is counted from
  its start to the drain's last packet. It is not carried to the next
  drain: the drain keeps no state between calls (the caller passes only
  `from`), and the next drain sees that task's finish as `unmatched`, as
  before; its time from the next window's start to its finish is in neither
  window's busy time. `busy_open_ns` is the part of `busy_ns` that only these
  tasks add. Lane lines do not count running tasks at all, so with
  `busy_open_ns` above 0 the busy time can be larger than the lane sum.
- **How it is kept, with no heap** (`hwperf::Busy`): each task is added as
  it is paired (at its finish packet) to a sorted list of disjoint stretches
  in a fixed array of `BUSY_SLOTS` (8). A stretch is summed and dropped once
  no task can reach it again: it ends at or before the earliest start of a
  task still running and before the current packet. The stretches that end
  after that earliest start are joined into one, because the running task
  covers the gaps between them when it finishes (or is counted to the end).
  So with the stamps in packet order the list holds one stretch at most, and
  a long 3D with any number of short TAs inside it stays exact.
- **Past the limit, counted**: `busy_cut` counts each time the union may be
  off. Two cases: the slots are full (only with stamps out of order), and
  the oldest stretch is summed early; or a task reaches back before a
  stretch already summed, and its earlier part is left out. `busy_cut=0`
  means `busy_ticks` is exact. `decode.py` prints a `warning:` otherwise.
- **A wrapped stretch** (two ranges, "The read index") adds the two ranges'
  busy times. The task cut by the wrap is busy in the first range up to its
  last packet, and not after.
- **`start_ns`, `end_ns`** on a kick line: the task's start and finish
  stamps less the drain's first packet stamp (`Summary::first_ts`, the zero
  of `span_ticks` too), in ns at the core clock. They are on the firmware's
  clock only, so they do not depend on the clock pair. With them a reader
  sees which tasks overlapped. `decode.py` shows them as `start_us` and
  `end_us` in the kick table, and prints the busy time beside the lane sum.

These fields are only log text: `yd_pvr_hwperf_drain` and
`yd_pvr_hwperf_drain_join` return the write index. (The record form,
`yd_pvr_hwperf_drain_kicks`, shares `struct yd_pvr_hwperf_kick` with C.)

## Failed fence checks and gaps per kick (item hwperf-gap-report, plan #518)

The study of the post-to-start gap (`am62p-slow-terrain.md`, "Open") reads
three things per kick that the drain did not print or `decode.py` did not
work out: whether the firmware's fence check for the kick failed before it
ran, how long the lane stood between the previous task's finish and this
task's start, and which glmark2 frame the kick belongs to with its re-post
count. The kick line now ends with one more field when the drain read UFO
packets:

```
pvr-hwperf kick seq=<n> lane=<name> src=<ref|fb|none> k2s_ns=<ns> gpu_ns=<ns> post_ns=<ns|none> start_ns=<ns> end_ns=<ns> ufo_fail=<n>
```

- **`ufo_fail`** (`Task::ufo_fail`): the UFO packets of type `CHECK_FAIL` or
  `PRCHECK_FAIL` (`RGX_HWPERF_UFO_EV`, `rgx_hwperf_common.h:929-938`) whose
  `ui32ExtJobRef` is the task's `seq` and whose `eDM` is the lane's data
  master (`Lane::dm`: `TA` for the TA lane; `3D` for the 3D, partial-render
  3D and 3D-transfer lanes; `CDM`, `2D`, `TDM` for the others), seen in the
  same drained stretch before the task's start. A packet counts once,
  whatever its element count: one packet is one check the firmware made and
  found unmet; it checks again later (H2 of "(e)").
- **Left out without UFO packets.** The field is printed only when the drain
  read at least one UFO packet (`Summary::ufo`), so `ufo_fail=0` means the
  kick was checked and met, and a firmware or filter that sends no UFO
  packets leaves the line as it was. It is the last field, so a reader of the
  older format still reads the line.
- **What is not counted on a kick.** The reader keeps the failed checks of at
  most `UFO_PENDING` (8) kicks waiting to start, one entry per data master
  and `seq`; past that the oldest is dropped. A kick whose start falls in the
  next drain loses its count (the drain keeps no state between calls, as
  for the busy time). Every failed check is in `Summary::ufo_fail` either
  way; the totals line is unchanged and does not print it.

`decode.py` prints, after the per-kick table, the **gaps per kick**: one row
a kick line, in log order, with `post_to_start_us` (`src=ref` only),
`start_minus_prev_end_us` and `ufo_fail`, then a summary line per lane and
one for `ufo_fail`.

| column | from | clocks |
|---|---|---|
| post to start | the line's `k2s_ns`, `src=ref` | CPU post, firmware start |
| start minus previous end, S(N) - E(N-1) | the line's `start_ns` less the `end_ns` of the line before it on the same lane in the drain | firmware only |
| ufo_fail | the line's `ufo_fail` | count |

S(N) - E(N-1) splits a long post-to-start: small, the lane was still busy
with the task before and the kick waited for it (H3); large with failed
checks, it waited for a fence (H2); large without them, the firmware took the
time on its own. Kick lines come in finish order and a lane runs one task at
a time, so the line before on the lane is the task before. The first line of
a lane in each drain has none (`-`), as has a line without `start_ns`.

For the glmark2 sample's per-frame drains (`glmark2-hwperf: <scene> frame
<n>: reposts +<r> (total <t>): drain begin` .. `drain end`), each framed
drain ends with a `glmark2 frame:` line (the re-post count, kick lines, the
largest post-to-start and S(N) - E(N-1), the `ufo_fail` sum), and the output
ends with a list of the frames, one row each, and how many had a re-post.
`tools/pvr-hwperf/README.md` gives the exact lines.

### Open questions from one log (`--open-questions`)

`decode.py --open-questions` prints the numbers behind the two open
questions of `am62p-slow-terrain.md` and one verdict line each. It reads only
the kick lines above, so it needs a log with `post_ns`, `start_ns` and
`end_ns`, and for Q2 the glmark2 per-frame markers.

**Q1, what the firmware does between a queued kick's post and its geometry
start.** For every `ta` kick with `src=ref` whose post-to-start K is at least
500 us and which has a `ta` kick before it in the same drain, the post on the
drain's clock is `S - K`. Up to the previous kick's end E the kick waited for
that kick (`min(max(E - (S - K), 0), K)`); the rest of K the lane was free
and the firmware held the kick. A kick whose waiting is at least half of K is
`wait-for-previous`, otherwise `fw-held`. `S - E` is printed beside them. The
`Q1:` line is `wait-for-previous` or `fw-held` if every kick agrees, `mixed`
if not, and `insufficient data` if no slow kick has a previous `ta` kick and
the three fields (the first `ta` kick of a drain has none).

**Q2, why the once-a-frame fence is met only after the re-post.** For each
glmark2 frame with `reposts +N` the stalled kick is the `ta` or `3d` line with
the longest post-to-start, if that is at least 10 ms. The line prints the
`ta` and `3d` lines (post-to-start, start, end, `ufo_fail`) of that seq and of
seq+1..seq+3. `cause2`, nothing started until the re-post: the stalled seq's
geometry itself started 10 ms or more after its post. `cause1`, geometry ran
but the fence was not signalled: the geometry started at once and the late
line is the `3d` one. `insufficient data` if the frame's drain holds no
stalled kick or the `ta` line lacks its start or end. The thresholds are the
`SLOW_NS` and `STALL_NS` constants of `decode.py`, and the block names them.

Each Q2 line also checks the waited fence's own kick (the stalled seq's `3d`
line) against the re-post, taken `REPOST_NS` (20 ms) after that kick's post on
the drain's clock (post = start - post-to-start). Started and not finished
then: **running**, the fence was late and the re-post did not unblock it. Not
started yet: **idle**, the re-post came first. Done before it: **finished**.
`Q2 summary:` counts the three.

### What limits a drain

A joined drain (`hwperf::drain_log_with`) prints the totals line, the lane
lines, the `pvr-hwperf-k2s:` line and then one kick line for every completed
task of the stretch, in finish order. It stores no task, so it has no cap on
kick lines. Only the record form, `hwperf::drain_kicks`, which prints no kick
lines, still writes at most `KICK_LINES` records. What limits a drain:

- **The firmware's buffer.** `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF_BUF_KB` bytes
  (`YdPvrFwinit::hwperf_buf_size`, else `fwinit::HWPERF_BUF_DEFAULT`) hold
  the packets since the last drain. The drain frees the space
  (`store_ridx`) only after its last line is printed. Packets that find no
  room are dropped: drain often enough, as case 216 and the glmark2 sample
  do once a frame.
- **The post-time ring.** `kick_times::PostRing` keeps the last `POST_RING`
  kicks, fewer than a long drain can hold. An older kick still has its line,
  with `post_ns=none`, `ctx=none` and `src=fb` (`src=none` with no
  `FW_BGSTART` before it). Its `k2s_ns` does not run from its post; with
  `src=fb` it counts in `k2s_fb_n`. `decode.py` prints `-` for its post time and
  post-to-start and leaves it out of the post-time summaries, the per-kick
  intervals and the `--open-questions` verdicts that need a post time. The
  lane table's kick-to-start total and mean mix both kinds: read `ref_n` and
  `fb_n` on the `pvr-hwperf-k2s:` line, which `decode.py` does not read.
- **Tasks without a line.** A task still running at the drain has none, in
  this drain (`open=`) or the next (`unmatched=`: the drain keeps no state
  between calls). Nor has a task cut by the buffer's wrap (`open=`,
  `unmatched=`) or a start beyond the `MAX_OPEN` a lane holds (`overflow=`).
  A reader error (`err=` not `None`) ends the walk of that range early.

What to check in a log, on each totals line:

- `fw_drops`: the firmware's own drop count (`ui32HWPerfDropCount`), which the
  host never resets. A rise since the previous drain means packets were lost.
- `dropped`: gaps in the packet ordinals within the stretch read. It does not
  count a gap across a wrap or between two drains, so 0 alone does not mean
  nothing was lost.
- `err`, `unmatched`, `open`, `overflow`, as above.
- The number of kick lines against `tasks=`: the console or the logger can
  lose lines, and the drain cannot tell. `decode.py` notes the difference
  when the kick lines carry `post_ns`.

**Logs of older drivers.** Before a drain printed every task, it printed only
the first `KICK_LINES` of them and left no mark for the rest. For a drain with
exactly 80 kick lines whose totals count more tasks, `decode.py` warns in its
table, prints Q1 as `insufficient data` (or `lower bound: <verdict>`), and
starts the Q2 line of a frame with such a drain with `lower bound` (or
`insufficient data`); the summary counts then are lower bounds.

## GPU time per GL context

An application with two GL contexts, for example a web page drawn into a
texture with one and the window (Slint) drawn with the other, needs each
context's GPU time. The kick line ends with one more field when the drain
is given a join (always so in `drain_log_with`):

```
pvr-hwperf kick seq=<n> lane=<name> src=<ref|fb|none> k2s_ns=<ns> gpu_ns=<ns> post_ns=<ns|none> start_ns=<ns> end_ns=<ns> [ufo_fail=<n>] ctx=<0xN|none>
```

- **What names the context.** The HWPerf packet carries two words that look
  like it and neither separates GL contexts. `ui32DMContext` is the firmware
  render context, and the driver builds one for the process
  (`render::ctx_init`, called once from `driver/src/pvr_render.c`), so every
  GL context's kicks carry the same value. `ui32WorkTarget` is the HWRT
  dataset, picked by the target's size and samples (`render::hwrt_get`), so
  two contexts that draw targets of one size share it, and one context's
  frames move between the two members of its pair. The kick has to say whose
  it is, so the library writes it into the kick descriptor:
  `pvr_render_kick.ctx` (offset 12, padding before; the size stays 352).
- **The value.** The PowerVR backend sets it when it closes a frame, from
  `gl::context::current_id`: the current context's pool slot plus one, 0
  when none is current. The frame belongs to the current context, because a
  context switch flushes the frame of the context it leaves before the new one
  is current (`egl.rs` `make_current`, `context.rs` `destroy_with`). A later
  context can take the slot, and so the number, of one that was destroyed.
- **The way to the line.** `render::submit` passes it to
  `kick_times::post_recorded`, which keeps it in the post ring next to the
  post time (`PostSlot::ctx`, in place of the old padding). The drain's join
  reads both (`hwperf::Posted`), and `Task::ctx` carries it to the line.
  `ctx=0x0` is a kick that named no context, `ctx=none` a kick the post ring
  no longer holds (the same cases as `post_ns=none`). The firmware never sees
  the value.
- **The field is the last one**, so older readers keep reading the line.

`decode.py` prints, after the gaps per kick, one row per context: the kick
lines, the TA and 3D GPU time (the other lanes in one column) and the
context's busy time, the union of its lines' `start_ns`..`end_ns`. A context's
own TA and 3D at once count once; two contexts' busy times can overlap, so
they do not add up to the drain's busy time. Like the other kick tables it
covers only the kick lines in the log ("What limits a drain").
`tools/pvr-hwperf/README.md` ("The GL contexts") gives the exact columns.
