<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: Toradex Luna SL1680 (Synaptics SL1680, PowerVR GE9920)

> Citation check, 2026-12-04: these commit hashes cited in this note do not resolve in the clone (a branch that was rebased or squashed away, or a commit that never reached origin/main); no replacement commit was found: `16f46a4d`, `8e5a5ff4`, `4f069ab1`, `add26c03`. Other bare hex tokens in the note are data (checksums, record words, register values), not commits.

The Toradex Luna SL1680 pre-study (Synaptics SL1680, PowerVR Series9XE
GE9920, BVNC 29.14.108.208): looked into and dropped on 2026-11-29. What is
public (the DDK 25.1 kernel side, the firmware), the differences from the
BXS-4-64, and what stands in the way (a GPU started through the TEE, a MIPS
firmware processor, no Zephyr SoC, no open compiler reference).

Date 2026-11-29, main `d207ede5`. Host research only: no file under `src/`
or `tools/` changed, no board run, no board in the lab.

**Verdict: looked into and dropped by the owner on 2026-11-29. Not scheduled,
no issue open.** The GPU's kernel-side source and its firmware are public, so
the port is possible in principle. It was dropped for its cost: the GPU is
started through the SoC's TEE, its firmware processor is MIPS where the
AM62P's is RISC-V, Zephyr has no SL1680, and no open compiler exists for this
core to check ours against (section 4). This note keeps what was found, so
that a later look does not repeat the search.

## 1. How this note was made

- **Synaptics' public repositories** (`github.com/synaptics-astra`), branch
  `scarthgap_6.12_v2.6.1`, read through the GitHub API on 2026-11-29:
  `linux_6_12-drivers-synaptics` at `16f46a4d` and `sysroot-linux-baseline`
  at `8e5a5ff4`. Paths below are relative to those repositories.
- **Linux** `master` at `4f069ab1` (`drivers/gpu/drm/imagination/pvr_drv.c`
  and the binding `Documentation/devicetree/bindings/gpu/img,powervr-rogue.yaml`).
- **linux-firmware** `main`, the listing of `powervr/`.
- **Mesa**: the PowerVR driver page (`docs.mesa3d.org/drivers/powervr.html`)
  and the vendored `third_party/mesa-26.2.1`.
- **Zephyr** `main` at `add26c03`, the listings of `boards/syna` and
  `boards/toradex`.
- **This tree**: `third_party/ti-img-rogue-ddk-25.2`, for the comparison with
  the BXS-4-64.

**Not read:** Mesa's `src/imagination/common/device_info` on `main` (the
fetch was refused; the driver page stands in for it), the firmware binary and
the closed libraries themselves (listed only, not downloaded), the SL1680
data sheet, the Luna's schematics, Synaptics' TEE and pre-boot sources. No
statement below rests on them.

## 2. What is public

| Item | Where | Finding |
|---|---|---|
| Core | `soc/berlin/modules/rogue/dolphin_config_kernel.h` (the SL1680 configuration) | BVNC **29.14.108.208** |
| Kernel-side source | `linux_6_12-drivers-synaptics`, `soc/berlin/modules/rogue/` | Dual MIT/GPLv2, DDK **25.1** build 6794074 (`include/pvrversion.h`) |
| Core definition | `include/km/cores/rgxcore_km_29.14.108.208.h`, `include/km/configs/rgxconfig_km_29.V.108.208.h` | Features and errata readable |
| Firmware | `sysroot-linux-baseline`, `data/gfx_prebuilt/imagination/sl1680/fw/rgx.fw.29.14.108.208` | 155,648 bytes |
| User space | same repository, `sl1680/aarch64-poky-linux/` | Binaries only: `libusc.so`, `libglslcompiler.so`, `libGLESv2_PVR_MESA.so`, `libsrv_um.so` |

The firmware and the user-space libraries carry Imagination's "Strictly
Confidential License" (`data/gfx_prebuilt/imagination/LICENSE`): they cannot
be redistributed, so the firmware would be "separately supplied", as on the
AM62P.

Nothing upstream knows this core:

- Linux's binding lists GX6250, GE7800, AXE-1-16M, BXE-2-32, BXM-4-64 and
  BXS-4-64, and no Synaptics SoC.
- linux-firmware's `powervr/` holds three files: 33.15.11.3, 36.52.104.182
  and 36.53.104.796.
- Mesa's driver page lists no Series9XE core in any of its three groups, and
  the vendored Mesa 26.2.1 has device info for the BXS-4-64 only.

## 3. Against the BXS-4-64

The feature list of `rgxconfig_km_29.V.108.208.h` against this tree's
`rgxconfig_km_36.V.104.796.h`:

- **Firmware processor:** `RGX_FEATURE_MIPS` here, `RGX_FEATURE_RISCV_FW_PROCESSOR`
  on the BXS-4-64. The start sequence, the firmware's own MMU set-up
  (`src/rgxmipsmmuinit.c`) and the image layout differ.
- **Size:** 2 clusters, 2 raster pipes, 8 ISP IPP pipes, a 128 KB SLC in 2
  banks; the BXS-4-64 has 1, 1, 6 and 16 KB in 1 bank.
- **Shared:** `XE_ARCHITECTURE` 1, `ROGUEXE`, the simple internal parameter
  format version 2, 16x16 tiles, `TPU_DM_GLOBAL_REGISTERS`,
  `PBE2_IN_XE`, a 40-bit virtual address space.
- **Only here:** `FASTRENDER_DM`, `PBE_CHECKSUM_2D`, `TDM_PDS_CHECKSUM`,
  FBCDC 4 (50 on the BXS-4-64).
- **Errata:** the BXS-4-64's set (BRN 71317, ERN 42290, 42606, 47025, 57596)
  plus BRN 63553, BRN 68186 and ERN 66622.

## 4. What stands in the way

1. **The GPU is started through the TEE.** The configuration defines
   `SUPPORT_TRUSTED_DEVICE`. The driver registers a trusted application,
   `ta/libgfx_img.ta`, with Synaptics' TEE client API and reaches the GPU
   through it (`src/gpu_tz.c`): sending the firmware image, the firmware
   parameters and page-table address, the power parameters, RGX start and
   stop, and the core clock on one of the three SoCs. The firmware lives in a
   secure heap (`src/sysconfig.c`). Zephyr would have to speak that TEE
   protocol from the normal world; the AM62P has no such layer. Whether the
   SL1680 lets the normal world touch the GPU's clock and registers without
   the TEE was not established.
2. **Zephyr has no SL1680.** `boards/syna` holds the SR100 only, and
   `boards/toradex` has no Luna. A SoC port, a boot route behind Synaptics'
   pre-boot and TEE, and a display driver would all be new.
3. **No reference for the shader compiler.** `src/pvr` follows Mesa's design
   for the BXS-4-64. Mesa has nothing for a 29.x core, and the public sources
   do not say whether its USC instruction set and PDS programs match the
   BXS-4-64's. The only thing to compare against would be the output of the
   closed `libusc.so`.
4. **The firmware interface is one DDK release away.** The kernel side here
   is 25.1, this tree's reference is 25.2. The two were not compared, so
   the command numbers and structure layouts cannot be assumed equal.

## 5. If this is taken up again

The first two things to learn on a board, both under Synaptics' Linux:

- Read the GPU's core id register and confirm BVNC 29.14.108.208.
- Find out whether the GPU's clock and registers can be driven without the
  TEE. If not, item 1 of section 4 decides the cost.
