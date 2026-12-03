<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: LattePanda (Intel integrated graphics)

Date 2026-12-03, main `f47c42e559`. Host research only: no file under `src/`
or `tools/` changed, no board run, no board yet.

**Verdict: an open route exists for the whole path, and nothing found
forbids it. The port is not scheduled.** For the LattePanda Mu with the
N100 or N305 (Alder Lake-N), every part has a reference that was read on
disk and may be mixed with this project's Apache-2.0:

- **Shader compiler and command stream:** Mesa's Intel compiler, state
  tables and `iris` driver are MIT.
- **GPU control:** Linux `i915` is MIT almost throughout, and on this GPU it
  can submit work without any firmware.
- **Operating system:** Zephyr has Alder Lake-N boards upstream and boots
  them as a UEFI application.
- **Firmware:** none is needed for the GPU on this route. The optional
  Intel files may be redistributed in binary form.

The cost is that all of it is new to this project: a fifth GPU back end, a
new instruction set, and the first x86-64 target (section 4).

The reading of the licences is this project's own reading of the texts, not
legal advice.

## How this note was made

Read on disk:

- **Mesa 26.2.1** (the release tree, `VERSION` 26.2.1). The licence of each
  source file was counted with `grep` for the MIT text or SPDX tag and for
  the GPL text or SPDX tag. Paths are relative to that tree.
- **Linux 7.4-rc5**, commit `d06ce6f1eb5eeffd4ebcfde345dc34a98131d106`
  (2026-12-02), a sparse shallow clone of `drivers/gpu/drm/i915`,
  `drivers/gpu/drm/xe` and `include/drm/intel`. Same count.
- **`LICENSE.i915`** of `linux-firmware`, 2,080 bytes, fetched from a GitHub
  mirror (`wkennington/linux-firmware`); the canonical tree did not answer.
  Compare it with the canonical file before relying on it.

Read through the GitHub API: **Zephyr** `main` on 2026-12-03, `boards/intel`,
`boards/intel/adl/doc/index.rst` and the names in `drivers/display`.

From one web search only, not confirmed: the LattePanda product list
(section 1).

**Not read:** any LattePanda document (schematic, carrier, firmware setup),
Intel's hardware manuals, and the code of `i915` and `iris` beyond the lines
cited. Items that need them are marked **UNREAD**.

## 1. The boards

"LattePanda" is a family of x86 boards, all with an Intel processor and its
integrated GPU. From the search (not confirmed against the vendor's pages):

| Board | Processor | Intel GPU generation | Kernel driver |
|---|---|---|---|
| Mu | N100 or Core i3-N305 (Alder Lake-N) | Gen 12 (Xe-LP) | `i915` |
| Sigma | Core i5-1340P (Raptor Lake-P) | Gen 12 (Xe-LP) | `i915` |
| Mu Ultra | Core Ultra 5 226V / 7 256V (Lunar Lake) | Xe2 | `xe` only |
| 3 Delta | Celeron N5105 (Jasper Lake) | Gen 11 | `i915` |

This note studies the **Mu with the N100**: it is the current low-cost
module, and Zephyr and Mesa both name its processor line. Mesa's id table has
`CHIPSET(0x46d1, adl_gt1, "ADL-N", ...)` (`include/pci_ids/iris_pci_ids.h:188`)
and Linux lists `0x46D0` to `0x46D4` as Alder Lake-N
(`include/drm/intel/pciids.h:690`). Which id the N100 and the N305 report is
UNREAD (the board answers it).

The Sigma is the same GPU generation, so the same back end would serve it.
The Mu Ultra is a different case (section 3, "Lunar Lake").

## 2. The reference for the shader compiler and the command stream

Mesa 26.2.1, licence per source file:

| Directory | What it is | Files | MIT | GPL |
|---|---|---|---|---|
| `src/intel/compiler` | the shader compiler (NIR to the GPU's instructions) | 326 | 324 | 0 |
| `src/intel/isl` | texture and surface layout | 36 | 36 | 0 |
| `src/intel/common`, `dev` | device tables, helpers | 75 | 71 | 0 |
| `src/intel/blorp` | blit, clear, resolve | 11 | 11 | 0 |
| `src/gallium/drivers/iris` | the OpenGL driver for Gen 8 and later | 57 | 57 | 0 |

The files not counted as MIT carry no licence header that the two patterns
match; none is GPL.

- The state and command layouts are XML, `src/intel/genxml/gen120.xml` for
  this GPU (`gen125.xml`, `xe2.xml` and later for newer ones). They play the
  part that `v10.xml` plays for the Mali back end.
- `intel_device_info_adl_gt1` (`src/intel/dev/intel_device_info.c:983`) is
  the device record of the id above.
- `docs/features.txt` lists `iris` as complete for every OpenGL version up
  to 4.3 in the lines read; the OpenGL ES lines were not read.

So the host reference tool (the role of `pan_shc` and `v3d_shc`) and the byte
comparison of our compiler against Mesa's have the same footing as on the
four GPUs done.

## 3. The reference for GPU control, and firmware

Linux 7.4-rc5, licence per `.c`/`.h` file:

| Directory | Files | MIT | GPL |
|---|---|---|---|
| `drivers/gpu/drm/i915` (top level) | 156 | 152 | 4 |
| `drivers/gpu/drm/i915/gt` (engines, contexts, submission) | 226 | 220 | 6 |
| `drivers/gpu/drm/i915/display` | 345 | 341 | 3 |
| `drivers/gpu/drm/xe` | 553 | 509 | 45 |

The GPL files are not a source for our code; which files they are was not
listed.

**No firmware is needed to submit work on Alder Lake-N.** `i915` has two
ways to hand work to the GPU: through the GuC firmware, or directly through
the hardware's own execlist ports. `intel_engines_init`
(`gt/intel_engine_cs.c:1497-1502`) takes the GuC path only when GuC
submission is on, and the execlist path otherwise where the device has
execlists. `i915` treats Alder Lake-N as Alder Lake-P
(`i915_pci.c:864`: `INTEL_ADLN_IDS(..., &adl_p_info)`), whose default is GuC
submission (`gt/uc/intel_uc.c`, `uc_expand_default_options`), but that is a
default of the `enable_guc` parameter, not a hardware limit: the same
function leaves Tiger Lake and Rocket Lake, the same GPU generation, on
execlists. That execlists work on the N100 with GuC off is an inference from
this code, not a run: the first question for the board (section 5).

**The optional firmware and its licence.** The GuC (`adlp_guc_70.bin`) and
the display power firmware (`adlp_dmc`) are in `linux-firmware` under
`LICENSE.i915`: redistribution and use in binary form without modification
are permitted, with the copyright notice kept; "No reverse engineering,
decompilation, or disassembly of this software is permitted". Its patent
licence covers use "in combination with an operating system licensed under
an approved Open Source license", which Zephyr (Apache-2.0) is. If a later
step wants one of these files, it stays out of this tree and is supplied at
build time, as the PowerVR firmware is.

**Lunar Lake (the Mu Ultra) is a different case.** `i915` has no Lunar Lake
entry; the `xe` driver has (`xe_pci.c:399`), and it names GuC, HuC and GSC
firmware for it (`xe_uc_fw.c:121-146`). `xe` has an execlist file
(`xe_execlist.c`), but whether Lunar Lake can run without the GuC was not
read. A Mu Ultra port would start from that question.

## 4. The board on Zephyr, and what is new for this project

- **Zephyr has the processor line.** `boards/intel/adl` holds
  `intel_adl_crb` and `intel_adl_rvp`; its document is titled "Alder Lake N",
  names the N100, N200, N300 and N305, and says the build makes a
  `zephyr.efi` that the board's UEFI firmware starts. So the standalone boot
  of `docs/standalone-boot.md` has a plain form here: an EFI file on the
  board's own storage. Whether the LattePanda's firmware starts an unsigned
  EFI file as shipped (secure boot off) is UNREAD; on PC firmware this is a
  setup option.
- **Display.** Zephyr has one Intel display driver,
  `display_intel_multibootfb.c`, a framebuffer handed over by the boot
  loader. The likely first form is the same idea: the UEFI firmware lights
  the panel, and our image points the display plane at our own buffer. The
  register reference is `i915/display` (MIT). UNREAD: the Mu carrier's
  outputs, and whether the firmware's mode can be kept.
- **New: x86-64.** All four back ends build for arm64 only:
  `tools/check.sh` names `aarch64-unknown-none` in 20 places and no x86-64
  target. The driver's Zephyr module, the OSAL and the gate rows need an
  x86-64 form. The host tests already run on x86-64, so the GL core and the
  compiler front end are not the risk; the driver side is.
- **New: PCI.** The GPU is a PCI device (bus 0, device 2). Its registers and
  its aperture are found through PCI configuration space, not a device-tree
  node. Our drivers have not used PCI; what Zephyr's PCIe support gives on
  this board is UNREAD.
- **New: the GPU's memory model.** The integrated GPU has no memory of its
  own: buffers are system pages mapped through the GPU's page tables (the
  global GTT and per-context tables). The reference is `i915/gt`.

## 5. Questions that need the board

1. Does the image start as an EFI file from the module's own storage, with
   the firmware as shipped?
2. With no GuC loaded, does an execlist submission run a batch on the N100?
   (Read the GPU id, bring up one engine, run a no-op batch, see the context
   switch interrupt.)
3. Can the display plane be pointed at our buffer while the firmware's mode
   stays, on the output the carrier has?
4. The PCI id and stepping of the N100 and of the N305.

## 6. A proposed item list

Sizes are against the done ports (`tools/cts/STATUS.md`, `CHANGELOG.md`).

| # | Item | Size, against the done ports |
|---|---|---|
| 0 | The UNREAD items and questions 1 to 4 of section 5 on a board (a note, no code of ours beyond probes) | small; decides the rest |
| 1 | x86-64 build of the driver module, OSAL and gate rows; Zephyr board definition from `intel_adl_crb` | new kind of work; no earlier port did it |
| 2 | Host reference tool from Mesa's Intel compiler, and its gate row | as `pan_shc` |
| 3 | `src/intel` power-up, page tables, one engine by execlists, one clear | as the "first light" of Mali / PowerVR |
| 4 | Online back end `src/shaderc/online/intel`: instruction tables, register allocation | the largest item, as on every port |
| 5 | Frame: 3D state from `gen120.xml`, vertex fetch, textures, blend, depth | comparable to `src/mali/frame*.rs` |
| 6 | Display plane | smaller than the Vivante or PowerVR display bring-up if question 3 is yes |
| 7 | `gl_test` sweep, glmark2, dEQP-GLES2 on the board | as on the three ports at 0 failures |

No item above is scheduled.
