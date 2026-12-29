<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# The Orange Pi Zero 2W's HDMI output under Zephyr

How the Allwinner H618 gets from "everything closed", which is how U-Boot's
`go` hands it over, to a 1280x720 or 1920x1080 picture at 60 Hz, and back to
off: the blocks, the order, the reason for each wait, the rule that keeps the
bus alive, and how the register values were checked against the same board
running Linux. The code is `soc::h618_display_chain` in `driver/rust`; the
images that run it are `tools/probes/orangepi_zero2w/opi_disp_*` (issue #33058).

## The chain

| Stage | Block | Code |
|---|---|---|
| 1 census | CCU, read only | `h618_display_chain::census` |
| 2 PLL | PLL_VIDEO0 1188 MHz, PLL_DE 600 MHz | `soc::h618_display::plls_on` |
| 3 clocks | the CCU's resets, clocks and bus gates | `de_clock_on`, `output_clocks_on` |
| 4 SRAM | SRAM C, the display engine's line memory | `sram_to_de` |
| 5 DE33 | mixer 0 running its background, no layer | `ip::sun_de33` |
| 6 TCON TOP | mixer 0 to TCON TV0 to HDMI | `ip::sun_tcon_tv::route` |
| 7 TCON TV0 | the timing, running | `ip::sun_tcon_tv::start` |
| 8 PHY wrapper | the reference resistor | `soc::h618_display::phy_wrapper_on` |
| 9 controller | its identity, its first access | `ip::dw_hdmi_tx::ids` |
| 10-12 controller | frame composer, PHY, video path | `ip::dw_hdmi_gen2` |
| 13 layer | interface channel 6 reads the framebuffer | `ip::sun_de33::layer_on` |
| 14 check | the line counter, the PHY's lock | `h618_display_chain::watch` |

Without a framebuffer (the link and the TCON's own pattern) the stages 4, 5
and 13 are left out and the display engine and PLL_DE stay closed.

**The display is cold at `go`.** The U-Boot on the card has no video driver for
this SoC, so nothing has opened a display clock since the reset. The chain does
not rely on it: a block that is open at stage 1 has everything turned off first.

**Why this order.** The TCON runs before the HDMI PHY because the PHY's PLL
takes its reference from the pixel clock. The PHY comes before the controller's
video path because `dw_hdmi_setup` in Linux has it so. The layer comes last, as
in Linux: until then nothing reads memory, so a wrong framebuffer address
cannot be the reason for a failure before stage 13.

**HDMI and not DVI.** Linux sends the AVI InfoFrame and scales the RGB to
limited range, which is the default of a CTA-861 mode, and the chain does the
same. A full-range picture without the InfoFrame would leave the range to the
sink's guess.

## The waits

| Wait | Bound | Why |
|---|---|---|
| a PLL's lock | 10 ms each | H616 User Manual 1.0, 3.3.3.5 step 4 |
| after the lock | 20 us | the same, step 5 |
| after gates and resets | 10 us | not documented; Linux has none |
| one PHY register over I2C | 10 ms | Linux waits up to 1 s and goes on; here a transfer that did not end is a failure |
| the PHY's lock and its loss | 10 ms | Linux reads five times, 1 to 2 ms apart |
| after the layer is off | 20 ms | longer than a frame: the display engine has finished reading |

`off` takes at most about 35 ms and can start from any state, a failed stage
or a fatal error included.

## The rule: no access behind a closed gate

An access to a block whose bus gate is closed or whose clock stands can stop
the bus. The probe's safety net is the SoC's watchdog, and whether its reset
works with the bus stopped is not known. So `soc::h618_display::Guard` stands
between the chain and the registers: before every access it reads the block's
gate, reset, clock and PLL in the CCU, and for the inside of the DE33 also its
own clock block. A closed block's access is not made, and the stage fails.

What the guard cannot see is a block that hangs although all of these are
open. For that the images record every access in memory before it is made
(`noua_trace`), so that the next boot names it.

## The golden dump

The values were not taken on trust. While Armbian's kernel drove a picture on
this board, a list of registers was read through `/dev/mem`: first the CCU's
words, then, only when they showed every block open, the blocks. Registers with
a side effect on reading or of unknown safety are not in the list: the HDMI
controller's interrupt, DDC, audio, CEC, HDCP and PHY I2C registers, mixer 1, the
IOMMU. The three dumps are
`driver/docs/orangepi-zero2w-display-dump-linux-<mode>.txt`.

`soc::h618_display_golden` runs the chain for each mode on a register model and
compares every dumped register. The ones that differ are in one list with a
reason each, and an entry that no longer differs fails the test. The 3840x2160
dump is a mode the chain does not run; it checks the timing formulas.

The same registers can be printed by the images, in the same format, so a
board's run compares line by line.

What the dumps cannot check: the PHY's own registers, whose values come from
Armbian's patch, and the colour space converter's coefficients, from Linux's
table.

## What reads differently than the documents say

- **TV_DEBUG bit 30** of the TCON is "the FIFO is in underflow status" in the
  manual. It is set under Linux in all three modes with a right picture. It is
  counted and printed and is no verdict. The proof that the scan runs is the
  line counter in bits 11:0.
- **TV_IO_TRI (0x8c)**: the manual's setup writes 0, "open output". Linux
  leaves all ones, tristate, and the HDMI works: it takes the pixels inside the
  chip.
- **The blender's background colour** reads 0 although Linux's driver writes
  opaque black. The register seems to have no alpha. The chain writes the colour
  without one; pipe 0's fill colour, which does have one, is the same colour.
- **Mixer 0's word at +4** is a status register in Linux's header. Its value
  differs between the dumps and is not reproduced.

## Memory

The `opi_disp_*` images' framebuffer is at 0x63000000, linear XRGB8888 without
padding: above the image and the kernel's virtual space, below the console's
copy at 0x64000000. The GPU probes' arena, 0x62000000 to 0x6301b000, would
overlap it, so an image that has both puts its framebuffer at 0x63200000. It is mapped Normal non-cacheable, because the
display engine reads the DRAM and not the CPU's caches. The display engine's
IOMMU is off after a reset and stays off, so the layer's address is physical.

## A GPU's render target as the layer

`opi_gpu_tri_hdmi` points the layer at the memory the Mali-G31 draws into
(`Show::Window`). No copy is needed:

- **Format.** The render target descriptor says R8G8B8A8, linear, no AFBC, the
  channels in order, so the bytes are R, G, B, A. That is the display engine's
  XBGR8888, code 5 (Linux `sun8i_mixer.h:85`, `sun8i_mixer.c:62-63`). ABGR8888,
  code 1, is the same bytes with the alpha used: a GL clear with alpha 0 would
  then show the background.
- **Lines.** Both sides count the pitch in bytes. The target's is 256.
- **Address.** The layer takes the physical address; the GPU has its own
  virtual one. The memory is non-cacheable for the CPU, and the fragment job's
  end cleans the GPU's caches.
- **Size.** A layer smaller than the screen has its size in the layer, the
  overlay and pipe 0, and its place in pipe 0's position word alone
  (`sun8i_ui_layer.c:89-94`, `sun8i_mixer.c:290-303`). It is not scaled: for the
  DE33's interface channels Linux uses the video scaler with its filter tables
  (`sun8i_ui_layer.c:101-105`, `sun8i_vi_scaler.c`), and the golden dump
  has it off, so nothing here could check its registers.
- **Which way up.** The layer's first line is the top one. GL's first line is
  the bottom one, so a frame drawn as into a texture, as `pf_tri`'s is, stands
  on its head. The layer has no register to turn it. The flip belongs to the
  draw: a surface that is shown is drawn top-down by a mirrored viewport, as
  `DrawCall::flip_y` in `src/mali/frame.rs` does for a window on the CSF Malis.

## An animated picture

`soc::h618_display_chain::flip`, called by `board_show()`
(`driver/zephyr/lib/board/orangepi_zero2w/board_orangepi_zero2w.c`), puts
another buffer on the screen in the vertical blanking.

- **What is written.** The overlay's address register alone. It is the one
  Linux gives a new buffer in (`sun8i_ui_layer_update_buffer`,
  `sun8i_ui_layer.c:122-146`). Linux then commits through the mixer's double
  buffer register on every display engine but the DE33
  (`sun8i_mixer.c:310-312`), so there is nothing to commit here either. The
  first buffer, and one of another shape, is written as a whole layer.
- **When.** The TCON sets a flag when the vertical blanking begins
  (`TV_VB_INT_FLAG`, H616 manual 7.1.6.2) and does so with its interrupt
  disabled: Linux's dumps and our runs read it set. The CPU clears it, then
  looks at it again and again, interrupts locked around each look. Set, with
  the look before no more than 100 us old: the blanking has just begun, and the
  address is written. Set, with an older look: the blanking may be over, so the
  flag is cleared and the next one waited for. The display engine starts
  `TV_CTL_REG`'s start delay after the blanking (7.1.6.7), 28 lines or about
  620 us at 720p, so the write is never made while a picture is read.
- **What is not known.** Whether the DE33 takes the address at once or at its
  next frame's start. Both show whole frames. With the second, a write in the
  blanking could come after the DE's own frame start and the old buffer be read
  for one more frame. So a buffer that has left the screen must rest for one
  more show before it is drawn into. EGL's ring of three buffers and an
  application's own three windows do that; two buffers would rest on the
  answer.
- **No interrupt.** The wait is a loop, because the image has nothing else to
  do in it. An application with work for the wait's time would take the TCON's
  interrupt.
- **Before the first picture** the display engine shows its background and no
  layer (`Show::Background`), so no memory is read before a frame is in it.

## Open until a board run

- Which of the background and pipe 0's fill colour shows beside a layer smaller
  than the screen. Both are set to the same colour.

- Whether the PMIC's 1.8 V rail for the HDMI is on without Linux having run
  since power was applied. The probes start after a Linux boot, whose driver
  turns it on; nothing here checks or sets it.
- Whether the TCON's start without the display engine's clock (the link and
  pattern images) counts lines as it does with it.
