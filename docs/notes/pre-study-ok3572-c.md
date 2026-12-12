<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Pre-study: Forlinx OK3572-C (Rockchip RK3572, Mali-G310)

The OK3572-C pre-study (Rockchip RK3572, an Arm Mali-G310 of arch 10.12, one core): what the board's own Linux shows, which kernel driver runs the GPU (Rockchip's mali_kbase CSF, not panthor), where gpu-mali and gl_test stop under it, and the ordered items of stage 5 that follow.

Date 2026-12-11, main `bcd806843`. The board arrived 2026-12-12 on the plan's calendar; nothing in the tree mentioned it before this note. Board observation only: nothing was flashed, no boot file or U-Boot variable was changed, nothing was kexeced, and no file under `src/`, `driver/` or `tools/` changed. Stage 5 ('More boards', `ROADMAP.md`, issue #7).

## How to read this note

Every claim carries its source in brackets:

- **[observe]** read on the board under Forlinx's factory Buildroot (Linux 6.12.58) over ssh and the serial console, read-only: the live device tree, `/proc/iomem`, sysfs, dmesg, `lsmod`, the process list.
- **[sources]** read on the host in public sources: Rockchip's BSP kernel (`develop-6.12` device tree), rkbin, Mesa, mainline Linux and U-Boot. Not Forlinx's tree; where [observe] and [sources] disagree, [observe] wins.
- **[gltest]** the two yakogl binaries `panthor-gl` and `panthor-gltest`, cross-built on the host and run on the board once, as an ordinary user process.
- **[kbase-vs-panthor]** host reading of Rockchip's `develop-6.1` kbase UAPI headers (UK 1.30). Not the 6.12 driver the board runs; see Risks.
- **[repo]** a file in this tree.

No board address, port, UART path or credential is written here; they are the farm's, not the tree's. No count, score or pass rate appears: none exists, as section 4 says.

## Verdict in eight lines

1. The GPU is a **Mali-G310** (Valhall, arch 10.12, one shader core, `core_mask` 0x1), the product line of the NanoPC-T6 comparison and the i.MX 95, not a G610. [observe][sources]
2. The kernel driver is **Rockchip's mali_kbase CSF** through `/dev/mali0`, not panthor. The `/dev/dri/renderD128` node belongs to the `rockchip` display driver. [observe][gltest]
3. The firmware is **CSF** (command stream frontend, Arm's `arch10.12` firmware), not JM (job manager). [observe][sources]
4. **gpu-mali does not get past device open** on this kernel: its OSAL refuses the driver name `rockchip`, and pointed at `/dev/mali0` the first `DRM_IOCTL_VERSION` fails. No frame was drawn. [gltest]
5. The compiler, frame builder and Mali model of `src/mali/` and `src/shaderc/online/mali/` apply unchanged to a G310 (`mali-g310-vs-g610.md`); what is missing is the kernel-facing back end (kbase OSAL or panthor on this SoC) and the RK3572 SoC module (clocks, reset, power domain). [repo][sources]
6. The boot chain is Rockchip's closed idbloader, then a FIT with ATF BL31, OP-TEE and a U-Boot 2017.09 derivative, then a boot FIT with the kernel. kexec is unavailable. [observe]
7. Everything that would put our image or a panthor kernel on the board needs the owner's say (eMMC or boot configuration); they are listed as open questions in section 6.
8. Next: a gpu-mali kbase-or-panthor decision, a standalone boot route, then dEQP-GLES2 with 0 Fail and the benchmarks (section 7).

## 1. The hardware

### 1.1 SoC and GPU identity

| Item | Value | Source |
|---|---|---|
| SoC | Rockchip RK3572 on Forlinx's OK3572-C | [observe] |
| GPU | Arm Mali-G310, Valhall, product 4 of arch 10.12; dmesg reports `arch 10.12.11`, one core (`core_mask` 0x1), revision r1p0 | [observe] |
| `GPU_ID` | `0xac74xxxx` family (arch 10.12, product 4 = G310); the variant is expected to be v2 (`CORE_FEATURES` 0x1) as on the Verdin iMX95 | [sources] |
| Firmware | CSF, Arm's `arch10.12` firmware | [observe][sources] |

Open question: the full `GPU_ID` word and `CORE_FEATURES` as read from the registers by our own code; the observation read the kernel's decoded line, and `src/mali/model.rs` needs no change only if the variant is the v2 one Mesa lists (`mali-g310-vs-g610.md`, "The variant is measured, not assumed").

### 1.2 Kernel driver, with the evidence

On this board the GPU is driven by Rockchip's **mali_kbase** (CSF flavour) and appears as `/dev/mali0`. Panthor is not in use. The evidence: [observe]

- the GPU's character device is `/dev/mali0`, and the vendor userland (`libmali`, EGL, GLES2, Vulkan; all Rockchip blobs) is installed and weston uses it;
- `/dev/dri/renderD128` is the `rockchip` DRM driver (display only), not a GPU render node;
- the BSP device tree's GPU node is `arm,mali-valhall`, the compatible kbase binds, not `arm,mali-valhall-csf` that panthor matches [sources];
- [gltest] confirms from the other side: our panthor OSAL stops on the driver name `rockchip`.

### 1.3 GPU resources from the live device tree [observe], cross-checked with [sources]

| Item | Value |
|---|---|
| MMIO base | `0x2d000000`, 2 MiB window (`0x200000`) |
| IRQs | SPI 334 (GPU), 332 (MMU), 333 (JOB) |
| Clocks | through SCMI (`CLK_GPU`); the BSP node also names `COREGROUP` and `STACKS` clocks |
| Power domain (`power-domains` property) | id 1 (`RK3572_PD_GPU` in the BSP) |
| Regulator | `vdd_gpu_s0` |
| OPPs | 300 to 1050 MHz |
| Power state at idle | `gpu off-0`; it turns on when a context opens |

The IRQ order in the BSP is by number; the GPU/MMU/JOB assignment above is the live one. The MMIO base and the interrupts match the BSP `develop-6.12` `rk3572.dtsi` [sources]; the live `/proc/iomem` and `/proc/device-tree` are the authority.

### 1.4 Display path [observe]

VOP2 to DSI to a 1024x600 panel on video port 1. HDMI is wired on the carrier but untested. Our own code would need the VOP2 and DSI programming, or the display could stay with the SoC's own scanout through a framebuffer U-Boot leaves.

Open question: the carrier board's DSI connector location, and the HDMI path (the RK3572 has a combo HDMI/eDP PHY). [sources]

### 1.5 Boot chain [observe][sources]

BootROM, then the idbloader (Rockchip's DDR blob and SPL), then a FIT holding ATF BL31 v2.12, OP-TEE 4.8 and a U-Boot 2017.09 derivative ("v5"; U-Boot from eMMC LBA 0x4000 per [sources]), then the boot FIT: the kernel (44.4 MiB, loaded at `0x40400000`) and the device tree (`0x48300000`). rkbin carries BL31, the DDR blob and the SPL for the RK3572; mainline U-Boot and Zephyr have no RK3572 support.

- **kexec is unavailable** on the board's kernel, so a running Linux cannot hand over to our image.
- Starting our image therefore means U-Boot (`go` or `bootm`) or replacing the FIT in the `boot` partition 3. Both change the boot configuration: section 6.
- A standalone image must call ATF through SMC for the GPU's SCMI clock and power, because the GPU clock is not a plain register gate. [observe][sources]

## 2. The open-source stack [sources]

- **Kernel.** Mainline has panthor for CSF Mali but, as far as read, no RK3572 clock, reset and power-domain support, and none of its device tree. Rockchip's BSP (`develop-6.12`) has the SoC and a kbase node.
- **Mesa.** Panfrost/PanVk cover G310 (arch 10.12) through the same Valhall CSF path used for the NanoPC-T6's G610; `src/panfrost/` is the reference our back end is byte-compared against.
- **Firmware.** Arm's `arch10.12` CSF firmware; the driver loads it from the root filesystem.
- **Bootloaders.** Rockchip rkbin (closed idbloader parts); U-Boot is the vendor 2017.09 tree. No mainline U-Boot or Zephyr port for the RK3572. The datasheet and TRM are the missing pieces for any own register programming.

## 3. What yakogl already has that applies

- `gpu-mali` is the Valhall CSF back end over panthor, proven on the RK3588 (NanoPC-T6, G610; `driver/docs/nanopc-t6-mali.md`). The shader side does not differ between G310 and G610; the one generated difference is the tile-buffer budget on G310 v1 to v3 (`docs/notes/mali-g310-vs-g610.md`). The i.MX 95 port already carries a G310 identity. [repo]
- A new SoC module is needed for the RK3572 (CRU, PMU, power domain, SCMI) beside `soc::rk3588`. [sources]

### The kbase-versus-panthor ABI gap [kbase-vs-panthor]

gpu-mali's panthor OSAL (`tools/mali/panthor/src/osal.rs`) is DRM-shaped: it opens a DRM node, checks the driver name, and issues `DRM_IOCTL_PANTHOR_*`. kbase has a different character-device ABI on `/dev/mali0`, read from Rockchip `develop-6.1`, UK 1.30:

- every panthor ioctl the OSAL issues has a kbase counterpart or none; the table of the study maps each (device version and queries, context/VM creation, buffer allocation and mapping, queue-group creation, queue binding and doorbells, tiler heap, sync/fence handling);
- kbase has no DRM version call, no GEM handles (buffers are kbase memory with its own flags and a mmap offset cookie), and different group-create layout and ring/doorbell rules;
- the study read headers only: not `base_csf_notification` fields, ring-wrap and doorbell semantics, or kernel `.c`. The board runs 6.12.58, so the ioctl set and `GROUP_CREATE` layout may differ from the 6.1 headers read.

Port options:

- **(a) a kbase OSAL** beside the panthor one, keeping gpu-mali's frame builder; works on the board as shipped, but the 6.12 ABI must be dumped from the live driver first.
- **(b) panthor on the RK3572**: a kernel with panthor and the SoC's clock/power glue, which means flashing or changing the boot configuration. Open question: needs the owner's say.
- **(c) the standalone route**: our own image drives the GPU registers without Linux; no kbase or panthor ABI at all, but the SCMI/SMC calls and the boot route come first.

## 4. How far gpu-mali and gl_test got under the board's Linux [gltest]

`panthor-gl` and `panthor-gltest` were cross-built on the host and run once as ordinary user processes on the board, weston still running and holding its context. Nothing on the board was changed. The runs stopped at device open; no frame, no case and no measurement exist, so there is nothing to record as a slice and no count, score or pass rate is given here. The verbatim stopping lines:

```
panthor-gl ... ERROR eglInitialize failed
panthor-gltest verdict case 0 ?: FAULT no case ran: gl_test_run returned -19
```

Why the kbase driver stops them: the panthor OSAL's `init` checks the DRM driver name and refuses `rockchip` (ENODEV, -19). Pointed at `/dev/mali0` instead (an extra read-only probe), the first `DRM_IOCTL_VERSION` fails with EPERM because kbase is not a DRM driver. The failing call sites are the driver-name check in `init` in `tools/mali/panthor/src/osal.rs` and that first ioctl. Not done: the vendor-blob comparison (a gl_test built against the board's `libmali`), and checking which process holds the GPU.

## 5. What needs the board

- The full `GPU_ID`, `CORE_FEATURES` and `TILER_FEATURES` read by our own code, and the live kbase ioctl numbers and version (to port against 6.12 rather than 6.1).
- If option (a): every kbase ioctl of the OSAL's flow, run on the board, with weston stopped only if needed and restored afterwards (it starts from an init script at boot).
- The blob path for comparison: a gl_test built against `libmali`.
- The board has no compiler, python or dtc; everything is cross-built on the host and copied over. About 13 GB is free on `/`.
- The display: which connector the panel is on, and HDMI.

## 6. Risks and open questions

The board's description forbids flashing the eMMC or changing the boot configuration without the owner's say. Everything below needs it, and none was done.

- Open question: may a kernel with panthor (and RK3572 clock, reset and power-domain glue) replace or sit beside Forlinx's kernel? It is the cheapest route to our gpu-mali as written, but changes the boot FIT or the kernel module set.
- Open question: may U-Boot start our image (`go` from the console, or a changed boot script/env)? How is the Forlinx U-Boot configured (autoboot, environment)? Does it allow `go` without changing boot files?
- Open question: may the FIT in `boot` partition 3 be replaced for a standalone image, with a recovery route?
- Open question: is an SD-card boot route possible that leaves the eMMC alone (the carrier supports boot from it and has boot-order resistors; can `SARADC_VIN0_BOOT` be set without a hardware change)?
- Open question: is a Zephyr SoC and board port for the RK3572 wanted, since Zephyr has none?
- Open question: one software `reboot` with the console captured and no key sent to U-Boot, to read its banner; not done.
- Risk: the ABI read is of 6.1 headers, the board runs 6.12.58. Risk: the BSP device tree is Rockchip's, not Forlinx's; the live tree is the authority. Risk: the GPU is shared with weston, so a measurement competes for it. Risk: the datasheet and TRM are not in hand.

## 7. Proposed items, ordered

1. **Identity read and ioctl dump** (board, no change): read `GPU_ID`/`CORE_FEATURES` and dump the live kbase driver's ioctl numbers and version; decide kbase OSAL against panthor from them. Small.
2. **gpu-mali port**: the SoC module for the RK3572 and, per the owner's choice, either (a) a kbase OSAL or (b) panthor on this kernel. The first target is `gl_test_run` getting past device open.
3. **Standalone boot**: the route from section 6 the owner approves (U-Boot `go`, FIT replacement or SD boot), the SCMI/SMC calls to ATF for the GPU clock and power, and a console.
4. **dEQP-GLES2 with 0 Fail** on the board, the slice under `tools/cts/log/` as the record.
5. **The benchmarks** on the same image.
