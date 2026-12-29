#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# board-stage.sh -- one board run of the ES 2.0 sign-off, from HEAD, as one
# command: what a board stage of connected's settings for the project runs,
# and what a person runs by hand on a board they hold.
#
#   tools/cts/board-stage.sh <board> common   the common set (tools/cts/common-tree.txt)
#   tools/cts/board-stage.sh <board> deqp     the whole dEQP-GLES2 tree
#   tools/cts/board-stage.sh am62p ms4        the AM62P's 4x multisample tree
#   tools/cts/board-stage.sh am62p gles3      the AM62P's whole dEQP-GLES3 tree
#   tools/cts/board-stage.sh pi4 gles3        the Pi 4's whole dEQP-GLES3 tree (tools/cts/pi4-gles3-tree.txt), built and run
#   tools/cts/board-stage.sh x2 common        the Armadillo-X2's gl_test and glmark2 images (build only)
#   tools/cts/board-stage.sh x2 deqp          the Armadillo-X2's dEQP-GLES2 tree image (build only)
#   tools/cts/board-stage.sh x2 gles3         the Armadillo-X2's dEQP-GLES3 tree image (build only)
#   tools/cts/board-stage.sh imx8mn common    the i.MX 8M Nano EVK's gl_test and glmark2 images (build only)
#   tools/cts/board-stage.sh imx8mn deqp      the i.MX 8M Nano EVK's dEQP-GLES2 tree image (build only)
#   tools/cts/board-stage.sh imx8mn display   the i.MX 8M Nano EVK's imx8mn_display800 image (800x800 inside HDMI; build only)
#   tools/cts/board-stage.sh stm32mp257f-dk common   the STM32MP257F-DK's gl_test and glmark2 images (build only)
#   tools/cts/board-stage.sh stm32mp257f-dk deqp     the STM32MP257F-DK's dEQP-GLES2 tree image (build only)
#   tools/cts/board-stage.sh pi5 common   the Raspberry Pi 5's gl_test image (GT), built and run
#   tools/cts/board-stage.sh pi5 deqp     the Pi 5's dEQP-GLES2 images (tools/cts/pi5-full-tree.txt), built and run
#
# The Pi 5 (V3D 7.1, rpi_5, the gpu-v3d71 table its boards/rpi_5.conf selects)
# is staged as the Pi 4 is: tryboot (no BOARD_BOOT, no clear_stale_once), the
# lease target:rpi5 (RESOURCE_RPI5_SSH) and target:rpi5-console
# (RESOURCE_RPI5_CONSOLE_HOST/_PORT), no BOARD_HDMI_TIMINGS (board.sh pi5 has
# no panel). `common` builds GT with tools/cts/cts-common.sh pi5 (the board71
# gl_test build line: rpi_5, -DYAKOGL_WERROR=ON) and runs it with TREE_ROWS
# set to GT's row of common-tree.txt. GM (glmark2) is a named gap: the stage
# prints why it is neither built nor run (its --off-screen canvas cannot start
# on a report-es2 build, and the 7.1 table samples no texture yet;
# docs/notes/rpi5-deqp-glmark2.md section 7, item 5). PI5_COMMON_GM=1 builds
# and runs GM beside GT (needs GLMARK2_SRC), for the session that lifts the
# gap. common-tally.py has no pi5 arm: the records are the result.
# `deqp` builds the images of tools/cts/pi5-full-tree.txt with
# tools/cts/pi5-deqp-images.sh (deqp-tree-images.sh's rpi_5 arm; stage 1:
# DEQP_WORK of the rpi_5 layout) into build/deqp/pi5-<sha8> and runs them with
# `tools/board.sh pi5 tree` into records/pi5/deqp-<sha8>. ms4 and gles3 are
# refused (exit 2).
#
# The i.MX 8M Nano EVK (imx8mn, tools/board/imx8mn.sh; Zephyr board
# imx8m_nano_evk/mimx8mn6/a53 of driver/boards/nxp/imx8mn_evk, the Vivante
# profile of the crate's vivante-imx8mn feature) is staged as builds only, as
# x2 is: no board command, no BOARD_HOST, no BOARD_UART, no lease, no
# BOARD_BOOT. Its images are the imx8mp build scripts with their imx8mn
# selection (IMX8MP_BOARD=imx8mn, tools/cts/imx8mp-env.sh): every image and log
# goes under $IMX8MP_OUT/imx8mn/ -- an imx8mn build never writes the Verdin's
# or the X2's directories -- as $IMX8MP_OUT/imx8mn/gltest-<sha8>,
# $IMX8MP_OUT/imx8mn/glmark2-<sha8> (common; glmark2's sample defaults,
# GLMARK2_SRC) and $IMX8MP_OUT/imx8mn/deqp-<sha8> (deqp: the whole dEQP-GLES2
# table of tools/cts/imx8mp-full-tree.txt, one image; the board has the same GPU
# family, so the table's split is the i.MX8MP's). The dependency layout is the
# imx8mp one, as x2's. Running them is tools/board.sh imx8mn run (a person or
# the board runner holds the board). ms4 and gles3 are refused (exit 2): the
# board has neither tree yet.
#
# The STM32MP257F-DK (the name tools/board-stm32mp2.sh prints in its verdict
# line) is staged as builds only, as x2 is: no board command, no BOARD_HOST,
# no BOARD_UART, no lease. `common` builds driver/samples/zephyr/gl_test for
# stm32mp257f_dk/stm32mp257fxx/a35 (the board files boards/stm32mp257f_dk_*,
# src/main_stm32mp2.c) with -DYAKOGL_WERROR=ON and -DCONFIG_GL_TEST_MP2_SET_HEAD=y
# (case 1 alone, the DK's first GL run). The watchdog marker ("gc_wdog_arm:
# armed") comes from the board layer's stm32mp2/app.conf
# (CONFIG_YAKOGL_STM32MP2_WDOG=y), and the stage checks the built image for it
# (the runner refuses an image without it). The image ends at
# build/common/stm32mp257f-dk-<sha8>/zephyr/zephyr.bin (log: the same name with
# .log); running it is `tools/board-stm32mp2.sh run`, a board step held by a
# runner. `common` then builds driver/samples/zephyr/glmark2 for the same board
# (boards/stm32mp257f_dk_*, needs GLMARK2_SRC) with -DYAKOGL_WERROR=ON and
# -DCONFIG_GLMARK2_SIZE="800x600" (ROADMAP.md stage 2 measures at 800x600; the
# board conf's own size is not used), the default scene list, no knob
# (docs/notes/stm32mp257f-dk-glmark2.md section 2), with the same marker check,
# to build/common/stm32mp257f-dk-glmark2-<sha8>/zephyr/zephyr.bin (log: the same
# name with .log). Both images of `common` must lie inside the runner's load
# window 0xa0000000..0xb0000000 (readelf of zephyr.elf), else exit 2. Running the
# glmark2 image is one one-shot of RUN_BOUND=960: `tools/board.sh
# stm32mp257f-dk run`, never this stage's. ms4 and gles3 are refused (exit 2).
# The dependency layout is the imx8mp one without IMX8MP_OUT: the three entries
# every image needs, and for `common` GLMARK2_SRC.
# `deqp` builds driver/samples/zephyr/deqp for the same board with the whole
# dEQP-GLES2 table (tools/cts/imx8mp-full-tree.txt, 29 rows, one image, the
# x2 deqp shape) to build/deqp/stm32mp257f-dk-<sha8>/zephyr/zephyr.bin (log:
# the same name with .log). Its stage 1 is the DK's own (-mcpu=cortex-a35, the
# sample's README), not DEQP_STAGE1: DEQP_STAGE1_DK names it (no deps.toml
# entry; a stage 1 without build/modules/gles2/libdeqp-gles2-package.a stops
# the stage, exit 2). The built image must fit tools/board-stm32mp2.sh's
# limits, else the stage says which one it breaks and stops with exit 2 (the
# runner is not changed): zephyr.bin at most 34 MiB (DK_BIN_MAX, the free
# space of the card's bootfs) and the image's allocated sections inside
# 0xa0000000..0xb0000000 (readelf of zephyr.elf). The run is not this stage's:
# `tools/board-stm32mp2.sh run`, with RUN_BOUND=600 or more.
#
# The X2 (the Armadillo-X2, tools/board.sh's kexec-dev development board) is
# staged as builds only: this stage runs no board command for x2. It reads no
# BOARD_HOST and no BOARD_UART, sets no BOARD_BOOT (board.sh x2 is kexec-dev;
# the crash route is held by a runner, never by a stage), and clears no
# one-shot images (the X2 has no sudo and no /var/yakogl; board.sh x2 stages
# into /tmp/yakogl-kexec itself). The images are the imx8mp build scripts with
# their X2 selection (IMX8MP_BOARD=x2, tools/cts/imx8mp-env.sh):
# armadillo_x2/mimx8ml8/a53 with the watchdog marker ("gc_wdog_arm: armed")
# and the console from the sample's board conf (UART2), written under
# $IMX8MP_OUT/x2/ (IMX8MP_IMG_OUT) -- an X2 build never writes the Verdin's
# image directories beside it. The dependency layout is the imx8mp one (the
# same host entries; x2 common also reads GLMARK2_SRC: it builds glmark2
# 800x600, the sample's default 33 scenes, beside gl_test). The images end at
# $IMX8MP_OUT/x2/gltest-<sha8>, $IMX8MP_OUT/x2/glmark2-<sha8>, $IMX8MP_OUT/x2/deqp-<sha8> and
# $IMX8MP_OUT/x2/es3-<sha8>; running them is tools/board.sh x2 (a person or
# the board runner holds the board). x2 gles3 is the whole GLES3 mustpass as
# one table image (tools/cts/imx8mp-gles3-tree.txt, imx8mp-deqp-build.sh
# --gles3): its stage 1 is the gles3 one of imx8mp-deqp-stage1.sh gles3,
# DEQP_STAGE1_GLES3 (default $IMX8MP_OUT/deqp-stage1-gles3, shared with the
# Verdin), not the layout's DEQP_STAGE1; a missing one stops the stage (exit 2)
# before any build. ms4 has no X2 tree and is refused (exit 2).
#
# gles3 on the Pi 4 builds the images of tools/cts/pi4-gles3-tree.txt with
# `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh` into build/deqp/pi4-gles3-<sha8>
# and runs `tools/board.sh pi4 tree` (TREE_IMAGE_DIR, BOARD_MUSTPASS = the
# absolute tools/cts/gles3-mustpass.txt) into records/pi4/deqp-gles3-<sha8>. It
# boots by tryboot like the Pi 4 deqp stage (no BOARD_BOOT, no clear_stale_once).
# Its gles3 stage 1 is GLES3_WORK, else the sibling <DEQP_WORK>-gles3
# (docs/es3/board-recipe-pi4.md section 2: deqp-stage1-rpi_4b-gles3). Unlike the
# am62p arm it does not build one: a stage 1 without
# build/modules/gles3/libdeqp-gles3-package.a stops the stage (exit 2, naming it).
# TREE_ROWS (board.sh tree's row selection) is passed to board.sh tree and to the
# image builder's environment; pi4-deqp-images.sh itself builds the whole table
# (it takes labels, not rows). The dry run prints both commands, touches no
# board and needs no deps. BOARD_MUSTPASS from the caller wins.
#
# <board> is am62p, imx8mp, pi4, pi5, x2 or stm32mp257f-dk, as tools/board.sh names them. The images
# are built from HEAD (build/common/<board>-<sha8>, build/deqp/<board>-<sha8>)
# and the records go to records/<board>/{common,deqp,deqp-ms4}-<sha8>; a
# common run that succeeded also leaves records/<board>/<YYYYMMDD-HHMM>-common-<sha8>/,
# a hard-linked copy (cp -al) of common-<sha8>/ that a result can cite. Its stamp is
# the one of the oldest <YYYYMMDD-HHMM>-GM-<x> run directory in the record, else
# the time the run finished; one that exists is left alone; the stage prints one
# line naming it. common-<sha8>/ itself is unchanged. A run that
# that stopped resumes there (board.sh skips a row with a finished run). The
# common set's build resumes too: a complete image directory is reused, an
# interrupted one rebuilt (common-images.sh). A killed run can leave a
# once-*.bin in the board's stage directory: /var/yakogl, and /boot/yakogl for
# the Verdin's uboot-mmc route (where tools/board.sh stages, board.sh's own
# STAGE_DIR, commit fa93db4b). The run removes them before it starts: an UNDO
# line first, then the names.
#
# gles3 on the AM62P builds the 49 images of tools/cts/am62p-gles3-tree.txt
# (DEQP_MODULE=gles3, REPORT_ES2 off, each image checked with --gles3) into
# build/deqp/am62p-gles3-<sha8> and runs `board.sh am62p tree` into
# records/am62p/deqp-gles3-<sha8>. It needs a gles3 stage 1 and not the GLES2
# one (DEQP_WORK's tree need not exist): GLES3_WORK names it, else it is the
# sibling <DEQP_WORK>-gles3 of the layout's DEQP_WORK path (the deps layout:
# deqp-stage1-am62p-gles3 beside where deqp-stage1-am62p goes). A complete one
# (build/modules/gles3/libdeqp-gles3-package.a) is reused, else it is built there
# by `cts-build-zephyr.sh MODULE=gles3`, which takes nothing from the GLES2
# tree, only a VK-GL-CTS checkout with its external sources fetched (the
# layout's VK-GL-CTS; CTS= overrides). Also for gles3, from the environment:
#   TREE_ROWS         only those rows (3,5-9, counted from 0 as board.sh tree does)
#                     are built and run; the build log is then appended to build.out
#   DEQP_PVR_NATIVE_3D  0|1: -DCONFIG_DEQP_PVR_NATIVE_3D=<v> for every image
#                     (driver/samples/zephyr/deqp/Kconfig; unset: -1, the
#                     library's default). The arm is named in the build and
#                     record directories (...-n3d0, ...-n3d1) and in
#                     <records>/stage-notes.txt, so two arms never mix.
#   DEQP_PVR_NATIVE_ARRAY  0|1: -DCONFIG_DEQP_PVR_NATIVE_ARRAY=<v> for every image
#                     (am62p-deqp-images.sh's arm; unset: the library's default).
#                     Named in the build and record directories (...-narr0,
#                     ...-narr1) after any -n3d and before any -idiv, and in
#                     stage-notes.txt (...-n3d1-narr1-idiv1).
#   DEQP_PVR_INSTANCE_DIVISOR  0|1: -DCONFIG_YAKOGL_PVR_INSTANCE_DIVISOR=y/n for
#                     every image (zephyr/Kconfig, the crate's
#                     pvr-instance-divisor feature; unset: n, the software
#                     path). Like native 3D, the arm is named in the build and
#                     record directories (...-idiv1) and in stage-notes.txt;
#                     with both arms set the suffix is ...-n3d1-idiv1.
#   YAKOGL_MSAA_FBO   0|1: am62p-deqp-images.sh's arm, -DCONFIG_YAKOGL_MSAA_FBO=n/y
#                     for every image (the crate's msaa-fbo feature, GL_MAX_SAMPLES
#                     4 on the PowerVR; unset: y, the gles3 images' default). Named
#                     last in the build and record directories (...-msaa0,
#                     ...-n3d1-idiv1-msaa1) and in stage-notes.txt.
#   MSAA_FBO          1: every image also gets msaa-fbo.conf (the crate's msaa-fbo
#                     feature, GL_MAX_SAMPLES 4, BOARD-UNVERIFIED) in its
#                     -DEXTRA_CONF_FILE list: driver/samples/zephyr/gl_test/ or
#                     deqp/msaa-fbo.conf, added by the image scripts this stage
#                     calls (am62p-deqp-images.sh, common-images.sh,
#                     deqp-tree-images.sh via pi4-deqp-images.sh,
#                     imx8mp-gltest-build.sh, imx8mp-deqp-build.sh). Unset or 0:
#                     the commands are the ones without it. Refused for the
#                     stm32mp257f-dk. Named in a "MSAA_FBO=1" line before the
#                     first command, not in the directory names. The i.MX8MP's
#                     images run on the Armadillo-X2 (x2) while the Verdin
#                     i.MX8MP is away. The multisample dEQP filters:
#                     tools/cts/msaa-gles3-tree.txt.
#   PVR_ARM='<suffix>:CONFIG_A=y,CONFIG_B=10'  (am62p common only; refused for any
#                     other board or set): a glmark2/gl_test arm at one commit.
#                     The values are written to the overlay conf
#                     build/common/am62p-<sha8>-<suffix>.conf and passed as
#                     -DEXTRA_CONF_FILE (absolute path, after msaa-fbo.conf on
#                     gl_test) to both images (common-images.sh's PVR_ARM_CONF).
#                     The suffix (lower case, digits, '-') names the build
#                     directory build/common/am62p-<sha8>-<suffix>, the record
#                     records/am62p/common-<sha8>-<suffix> (so the slice is
#                     <date>-am62p-glmark2-<sha8>-<suffix>) and its
#                     stage-notes.txt; two arms never mix. Values: y, n, a number
#                     or a hex number. Unset: every command is the one without it.
#   BOARD_STAGE_DRY_RUN=1  print the commands, the rows and the directories,
#                     build and run nothing (needs no deps layout or board);
#                     it also names the directory a killed run's stale
#                     once-*.bin are looked for (below, board_stage_dir);
#                     for every board and set, it stops before the layout,
#                     the firmware copy, the lease, ssh and any build. For
#                     am62p gles3 it prints the same command lines (with
#                     their environment) as the real run, and lists the
#                     images with DEQP_MODULE=gles3 (the mustpass scoping
#                     the build does: a row it would refuse fails the dry
#                     run); tools/cts/board-stage-dryrun-selftest.sh checks it
#   RUN_BOUND, RETURN_BOUND, BOARD_MUSTPASS  am62p gles3: passed to board.sh
#                     tree, default 900, 240 and tools/cts/gles3-mustpass.txt
#                     (the capture outlasts the 600 s RTI watchdog's reset,
#                     docs/notes/pvr-3d-mipmap-hang.md section 8; board.sh's
#                     own defaults are 780/180 and the GLES2 list), printed on
#                     the board.sh line and kept in stage-notes.txt
#
# The board, from the environment (a farm stage gets it from its leases):
#   BOARD_HOST   user@host of the board's Linux; else RESOURCE_<B>_SSH, the
#                stage's lease of target:<b> (B = AM62P, IMX8MP, RPI4, RPI5)
#   BOARD_UART   host:port of the console's serial bridge (AM62P, Pi 4); else
#                RESOURCE_<B>_CONSOLE_HOST:RESOURCE_<B>_CONSOLE_PORT, the
#                lease of target:<b>-console. AM62P with a console lease held
#                by this agent (its MCP holds the bridge, a capture gets
#                "busy"): BOARD_UART=file:<path>, or BOARD_CONSOLE_LOG=<path>,
#                the console file the agent fills from serial_read
#                (tools/board.sh's "The am62p console file", README.md
#                section 2e); no RESOURCE_AM62P_CONSOLE_HOST/PORT is needed
#                reterminal (cm4): RETERMINAL_CONSOLE_LOG=<path> (or BOARD_CONSOLE_LOG)
#                is BOARD_UART=file:<path>, the console file route of a held
#                reterminal-console lease; no retry loop
#   BOARD_HDMI_TIMINGS  the Pi 4 panel's hdmi_timings (tools/board.sh); required
#                for pi4 only, optional for the reterminal
# The two Verdins boot by U-Boot from the eMMC (BOARD_BOOT=uboot-mmc), the
# Pi 4 by the firmware's tryboot (board.sh's default). Everything the build
# needs comes from tools/cts/deps-env.sh's layout; a missing entry is named and
# nothing runs (exit 2). Only the entries the board and the set read are
# required (needed_deps below): the shader compilers and Mesa trees the gate
# uses (PCO_SHC, MESA_PAN_TREE, GLSLANG, ...) are not, as no image is built
# with them (the generated shader tables are committed).
set -uo pipefail

# board_stage_dir: set STAGE_DIR for this board and route the way
# tools/board.sh sets its own STAGE_DIR (tools/board.sh lines 2185-2191,
# commit fa93db4b): imx8mp with BOARD_BOOT=uboot-mmc (unset here: the
# BOARD_BOOT:-uboot-mmc export further down this file, the export every
# non-Pi 4 stage runs under)
# stages the run family's one-shot images under /boot/yakogl; every other
# board and route keeps /var/yakogl (am62p's uboot-mmc staging too: board.sh
# keys the /boot choice on imx8mp alone). STAGE_DIR_RUNNER_OWNED mirrors
# board.sh's STAGE_BOOT there: /boot/yakogl is made by each run and rmdir'd
# again, and board.sh refuses a run when a /boot/yakogl exists at all (a
# leftover, board.sh line 2205) -- clearing the wrong directory leaves the
# run blocked. /var/yakogl is the board's own directory and is never removed.
board_stage_dir() {
    STAGE_DIR=/var/yakogl
    STAGE_DIR_RUNNER_OWNED=0
    if [ "${board:-}" = imx8mp ] && [ "${BOARD_BOOT:-uboot-mmc}" = uboot-mmc ]; then
        STAGE_DIR=/boot/yakogl STAGE_DIR_RUNNER_OWNED=1
    fi
}
# clear_stale_once: remove the one-shot images (and their .part halves) an
# earlier, killed run left in the stage directory board_stage_dir names
# (board.sh would refuse the run, or a later boot could pick one up). An
# UNDO line precedes every removal, in tools/board.sh's style (its
# uboot-mmc:disarm); then one line names what went. In the runner-owned
# /boot/yakogl case the empty directory goes too: a leftover one, even with
# nothing in it, is what board.sh's refusal reads. Needs BOARD_HOST; an
# unreachable board says nothing (as before).
clear_stale_once() {
    board_stage_dir
    local probe line leftovers gone dir_there=0 names=()
    probe=$(ssh -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
        "sudo -n sh -c 'test -d $STAGE_DIR && echo DIR_PRESENT; ls $STAGE_DIR/once-*.bin $STAGE_DIR/once-*.bin.part 2>/dev/null; :'" < /dev/null 2>/dev/null)
    while read -r line; do
        case "$line" in
        DIR_PRESENT) dir_there=1 ;;
        '') ;;
        *) names+=("${line##*/}") ;;
        esac
    done <<< "$probe"
    gone="${names[*]:-}"
    if [ -z "$gone" ] && { [ "$STAGE_DIR_RUNNER_OWNED" = 0 ] || [ "$dir_there" = 0 ]; }; then
        return 0   # the runner left nothing here
    fi
    leftovers=
    if [ "$STAGE_DIR_RUNNER_OWNED" = 1 ]; then
        echo "UNDO: nothing to undo: this removes the runner's own $STAGE_DIR/once-*.bin (and .part) and (if empty) $STAGE_DIR"
        leftovers=$(ssh -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
            "sudo -n sh -c 'rm -f $STAGE_DIR/once-*.bin $STAGE_DIR/once-*.bin.part; rmdir $STAGE_DIR 2>/dev/null; ls $STAGE_DIR 2>/dev/null'" < /dev/null 2>/dev/null) || leftovers=
    else
        echo "UNDO: nothing to undo: this removes the runner's own $STAGE_DIR/once-*.bin"
        ssh -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" \
            "sudo -n sh -c 'rm -f $STAGE_DIR/once-*.bin'" < /dev/null 2>/dev/null || :
    fi
    [ -n "$gone" ] && echo "board-stage.sh: removed stale one-shot image(s) from $STAGE_DIR: $gone"
    if [ "$STAGE_DIR_RUNNER_OWNED" = 1 ]; then
        if [ -z "$leftovers" ]; then
            echo "board-stage.sh: removed the empty leftover stage directory $STAGE_DIR"
        else
            echo "board-stage.sh: $STAGE_DIR still holds: $(paste -sd' ' <<<"$leftovers") (not the runner's own files: remove them by hand; tools/board.sh refuses the run while $STAGE_DIR exists)"
        fi
    fi
    return 0
}
# needed_deps <layout> <what> [board]: the deps.toml entries a stage reads,
# one per line. Read from what the builders take from the environment:
#   every image   the west workspace (cts-build-zephyr.sh, common-images.sh)
#   glmark2       (imx8mn only) the glmark2 source, and nothing else beyond the workspace and IMX8MP_OUT
#   common        the glmark2 source (common-images.sh, and the glmark2 images of x2, imx8mn and
#                 the DK; not pi5 unless PI5_COMMON_GM=1: GM is its named gap)
#   am62p         the PowerVR firmware header (copied below, never committed)
#   imx8mp        IMX8MP_OUT, the image directory of imx8mp-env.sh (board x2
#                 uses the same layout: its images go to $IMX8MP_OUT/x2/; not
#                 the DK: its image goes under build/common/)
#   deqp, ms4     stage 1: DEQP_WORK (am62p, pi4, pi5) or DEQP_STAGE1 (imx8mp, x2)
#   gles3         DEQP_WORK on the pi4 (its gles3 stage 1 sits beside it);
#                 not the am62p: its gles3 stage 1 is all it reads, built by the
#                 stage itself when missing (DEQP_WORK's GLES2 tree is not read);
#                 not board x2: its stage 1 is DEQP_STAGE1_GLES3, no deps.toml
#                 entry (default under IMX8MP_OUT), checked by the stage itself
needed_deps() {
    local layout=$1 what=$2 board=${3:-}
    printf '%s\n' ZEPHYR_WS WEST_VENV ZEPHYR_SDK_INSTALL_DIR
    [ "$what" = common ] &&
        { [ "$board" != pi5 ] || [ "${PI5_COMMON_GM:-0}" = 1 ]; } && echo GLMARK2_SRC
    [ "$what" = glmark2 ] && echo GLMARK2_SRC
    # display (imx8mn only): the sample needs the workspace, the SDK and the output directory, no source tree
    [ "$layout" = am62p ] && echo PVR_FW_BLOB
    [ "$layout" = imx8mp ] && [ "$board" != stm32mp257f-dk ] && echo IMX8MP_OUT
    if [ "$what" != common ] && [ "$what" != glmark2 ] && [ "$what" != display ] && ! { [ "$what" = gles3 ] && { [ "$board" = x2 ] || [ "$layout" = am62p ]; }; }; then
        if [ "$board" = stm32mp257f-dk ]; then :   # DEQP_STAGE1_DK, checked by the stage itself
        elif [ "$layout" = imx8mp ]; then echo DEQP_STAGE1; else echo DEQP_WORK; fi
    fi
    return 0
}

# check_deps <layout> <what>: succeed when every needed entry is present. The
# entries deps-env.sh --check reports missing that the stage does not read are
# not an error; a needed one (or an unreadable layout) prints and fails.
check_deps() {
    local layout=$1 what=$2 check rc=0 need line name missing=()
    check=$(tools/cts/deps-env.sh --check "$layout") || rc=$?
    [ "$rc" = 0 ] && return 0
    need=$(needed_deps "$layout" "$what" "${3:-}")
    while read -r line; do
        case "$line" in
        missing*) name=$(awk '{print $2}' <<< "$line"); grep -qx "$name" <<< "$need" && missing+=("$line") ;;
        esac
    done <<< "$check"
    if [ ${#missing[@]} -gt 0 ]; then
        printf '%s\n' "${missing[@]}" >&2
        return 1
    fi
    # exit 1 with no missing entry: no layout at all, say what deps-env.sh said
    grep -q '^missing' <<< "$check" && return 0
    [ -z "$check" ] || printf '%s\n' "$check" >&2
    return 1
}
# lossy_check REC...: tools/cts/board-stage-lossy.py over a tree record the stage
# just ran; exit 1 (a done_lossy row) or 2 (unreadable record) fails the stage
# with that code. Its row lines go to stdout, its summary to stderr.
lossy_check() {
    python3 -I "$(dirname "${BASH_SOURCE[0]}")/board-stage-lossy.py" "$@"
    local rc=$?
    [ "$rc" = 0 ] || { echo "board-stage.sh: tree record has done_lossy rows or is unreadable (board-stage-lossy.py exit $rc)" >&2; exit "$rc"; }
}
# dated_record REC: the citable twin of a common record. REC is
# records/<board>/common-<H8>; the twin is records/<board>/<stamp>-common-<H8>
# (cp -al), stamp from the oldest GM run directory in REC, else the clock.
# Prints one line; an existing twin is left alone.
dated_record() {
    local rec=${1%/} gm stamp dated
    [ -d "$rec" ] || { echo "board-stage.sh: no record $rec to date" >&2; return 1; }
    gm=$(find "$rec" -mindepth 1 -maxdepth 1 -type d -name '[0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]-[0-9][0-9][0-9][0-9]-GM-*' -printf '%f\n' | sort | head -n 1)
    if [ -n "$gm" ]; then stamp=${gm:0:13}; else stamp=$(date +%Y%m%d-%H%M); fi
    dated=$(dirname "$rec")/$stamp-$(basename "$rec")
    if [ -e "$dated" ]; then
        echo "board-stage.sh: dated record $dated exists, left alone"
    else
        cp -al "$rec" "$dated" || return 1
        echo "board-stage.sh: dated record $dated"
    fi
}
[ "${BOARD_STAGE_SOURCE_ONLY:-}" = 1 ] && return 0 2>/dev/null

usage() { echo "usage: tools/cts/board-stage.sh am62p|imx8mp common|deqp|ms4|gles3 | pi4 common|deqp|gles3 | reterminal|cm4 common|deqp | pi5 common|deqp | x2 common|deqp|gles3 | imx8mn common|deqp|glmark2|display | stm32mp257f-dk common|deqp" >&2; exit 2; }
die() { echo "board-stage.sh: $1" >&2; exit "${2:-2}"; }
[ $# -eq 2 ] || usage
board=$1 what=$2
case "$board" in
am62p) layout=am62p key=AM62P ;;
imx8mp) layout=imx8mp key=IMX8MP ;;
pi4) layout=rpi_4b key=RPI4 ;;
reterminal | cm4) board=reterminal layout=rpi_4b key=RETERMINAL ;;   # a CM4: the pi4 images and tryboot path, tools/board.sh reterminal, records/reterminal
pi5) layout=rpi_5 key=RPI5 ;;   # V3D 7.1: tryboot like the Pi 4; images tools/cts/pi5-full-tree.txt
imx8mn) layout=imx8mp key=IMX8MN ;;   # the imx8mp host layout, builds only like x2 (imx8mp-env.sh IMX8MP_BOARD=imx8mn)
x2) layout=imx8mp key=X2 ;;   # same host dependency layout as the Verdin (imx8mp-env.sh)
stm32mp257f-dk) layout=imx8mp key=DK ;;   # the three zephyr entries only (needed_deps); build only, like x2
*) usage ;;
esac
if [ "$board" = stm32mp257f-dk ]; then
    case "$what" in common | deqp) ;; *) die "$what is not staged for the stm32mp257f-dk: only 'common' (its gl_test and glmark2 images) and 'deqp' (its dEQP-GLES2 tree image), both build only; ms4 and gles3 are not its sets" ;; esac
fi
if [ "$board" = imx8mn ]; then
    case "$what" in common | deqp | glmark2 | display) ;; *) die "$what is not staged for the imx8mn: only 'common' (its gl_test and glmark2 images), 'glmark2' (its glmark2 image alone), 'display' (its imx8mn_display800 image) and 'deqp' (its dEQP-GLES2 tree image), all build only; ms4 and gles3 are not its sets yet" ;; esac
elif [ "$what" = glmark2 ]; then
    die "glmark2 is a stage of the imx8mn only (the other boards build glmark2 in 'common')"
elif [ "$what" = display ]; then
    die "display is a stage of the imx8mn only (the imx8mn_display800 sample)"
fi
if [ "$board" = reterminal ]; then
    case "$what" in common | deqp) ;; *) die "$what is not staged for the reterminal: only 'common' (glmark2 and gl_test, tools/cts/cts-common.sh reterminal) and 'deqp' (tools/cts/pi4-full-tree.txt, built and run by tools/board.sh reterminal tree)" ;; esac
fi
case "$what" in common | deqp | glmark2 | display) ;; ms4 | gles3)
    [ "$board:$what" = x2:ms4 ] && die "ms4 is the AM62P's tree; the x2 stage builds the gl_test image, the dEQP-GLES2 and the dEQP-GLES3 tree images, and runs no board"
    [ "$board" = pi5 ] && die "$what is not staged for the pi5: only 'common' (gl_test; glmark2 a named gap) and 'deqp' (tools/cts/pi5-full-tree.txt)"
    [ "$board" = am62p ] || [ "$board:$what" = x2:gles3 ] || [ "$board:$what" = pi4:gles3 ] || die "$what is the AM62P's tree only (and gles3 also the pi4's and the x2's)" ;; *) usage ;; esac

case "${MSAA_FBO:-}" in
'' | 0) ;;
1) [ "$board" != stm32mp257f-dk ] || die "MSAA_FBO=1 is not wired for the stm32mp257f-dk's images"
   echo "board-stage.sh: MSAA_FBO=1: the image scripts add msaa-fbo.conf to -DEXTRA_CONF_FILE (BOARD-UNVERIFIED)" ;;
*) die "MSAA_FBO must be 0 or 1, not '$MSAA_FBO'" ;;
esac

# dry run: name the directory a killed run's stale once-*.bin are looked for,
# before the layout and the board are read (board_stage_dir's rule is the one
# clear_stale_once uses, derived from tools/board.sh lines 2185-2191). The x2
# and DK stages clear nothing (they run no board, header); the Pi 4 stages
# nothing on its eMMC (tryboot).
if [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ] && [ "$board" != x2 ] && [ "$board" != imx8mn ] && [ "$board" != stm32mp257f-dk ]; then
    if [ "$board" = pi4 ]; then
        echo "board-stage.sh: dry run: no stale one-shot images to clear: the Pi 4 boots by tryboot, nothing is staged on its eMMC"
    elif [ "$board" = reterminal ]; then
        echo "board-stage.sh: dry run: no stale one-shot images to clear: the reTerminal (CM4) boots by tryboot, nothing is staged on its eMMC"
    elif [ "$board" = pi5 ]; then
        echo "board-stage.sh: dry run: no stale one-shot images to clear: the Pi 5 boots by tryboot, nothing is staged on its eMMC"
    else
        board_stage_dir
        if [ "$STAGE_DIR_RUNNER_OWNED" = 1 ]; then
            echo "board-stage.sh: dry run: stale one-shot images would be looked for in $STAGE_DIR (imx8mp with BOARD_BOOT=uboot-mmc: tools/board.sh stages there; an empty leftover $STAGE_DIR is removed too, board.sh refusing the run while it exists)"
        else
            echo "board-stage.sh: dry run: stale one-shot images would be looked for in $STAGE_DIR (tools/board.sh's default stage directory, the board's own: it is never removed)"
        fi
    fi
fi

cd "$(git rev-parse --show-toplevel)" || die "not in the repository"
H8=$(git rev-parse --short=8 HEAD)

# PVR_ARM (am62p common): '<suffix>:CONFIG_A=y,CONFIG_B=10', the arm of a
# glmark2/gl_test build at one commit (header). COMMON_BUILD and COMMON_REC
# are the directories of the common set; with an arm both carry -<suffix>.
# ARM_CONF is the overlay conf, written by the real run, printed by the dry run.
COMMON_BUILD=build/common/$board-$H8 COMMON_REC=records/$board/common-$H8
ARM_CONF= ARM_SUFFIX= ARM_LINES=()
if [ -n "${PVR_ARM:-}" ]; then
    [ "$board:$what" = am62p:common ] || die "PVR_ARM is for 'am62p common' only, not $board $what"
    ARM_SUFFIX=${PVR_ARM%%:*}
    [[ $PVR_ARM == *:* && $ARM_SUFFIX =~ ^[a-z0-9]+(-[a-z0-9]+)*$ ]] || die "PVR_ARM must be '<suffix>:CONFIG_A=y,CONFIG_B=10' with a suffix of lower case letters, digits and '-', not '$PVR_ARM'"
    ARM_VALUES=${PVR_ARM#*:}
    [ -n "$ARM_VALUES" ] || die "PVR_ARM '$PVR_ARM' sets no value"
    [[ $ARM_VALUES != *, && $ARM_VALUES != ,* && $ARM_VALUES != *,,* ]] || die "PVR_ARM '$PVR_ARM' has an empty value"
    IFS=, read -r -a ARM_ITEMS <<< "$ARM_VALUES"
    for item in "${ARM_ITEMS[@]}"; do
        [[ $item =~ ^CONFIG_[A-Z0-9_]+=(y|n|-?[0-9]+|0x[0-9a-fA-F]+)$ ]] || die "PVR_ARM value '$item' is not CONFIG_<NAME>=y|n|<number>"
        ARM_LINES+=("$item")
    done
    COMMON_BUILD=$COMMON_BUILD-$ARM_SUFFIX COMMON_REC=$COMMON_REC-$ARM_SUFFIX
    ARM_CONF=$PWD/$COMMON_BUILD.conf
fi

# pi4 gles3: the directories and the two commands' environments, built once so
# the dry run prints the words the real run prints and runs.
P4_BUILD=build/deqp/pi4-gles3-$H8
P4_REC=records/pi4/deqp-gles3-$H8
P4_TREE=tools/cts/pi4-gles3-tree.txt
P4_MUSTPASS=${BOARD_MUSTPASS:-$PWD/tools/cts/gles3-mustpass.txt}
P4_IMG_ENV=(DEQP_MODULE=gles3)
P4_BOARD_ENV=("TREE_IMAGE_DIR=$P4_BUILD" "BOARD_MUSTPASS=$P4_MUSTPASS")
[ -z "${TREE_ROWS:-}" ] || { P4_IMG_ENV+=("TREE_ROWS=$TREE_ROWS"); P4_BOARD_ENV=("TREE_ROWS=$TREE_ROWS" "${P4_BOARD_ENV[@]}"); }
p4_img_line() { echo "board-stage.sh\$ ${P4_IMG_ENV[*]} DEQP_WORK=$1 tools/cts/pi4-deqp-images.sh $P4_TREE $P4_BUILD"; }
p4_board_line() { echo "board-stage.sh\$ ${P4_BOARD_ENV[*]} tools/board.sh pi4 tree $P4_TREE $P4_REC"; }

# gles3: the arm and the directories, and the dry run, before the layout is read
if [ "$what" = gles3 ] && [ "$board" = am62p ]; then
    arm=
    case "${DEQP_PVR_NATIVE_3D:-}" in
    '') ;;
    0 | 1) arm=-n3d$DEQP_PVR_NATIVE_3D ;;
    *) die "DEQP_PVR_NATIVE_3D must be 0 or 1, not '$DEQP_PVR_NATIVE_3D'" ;;
    esac
    case "${DEQP_PVR_NATIVE_ARRAY:-}" in
    '') ;;
    0 | 1) arm=$arm-narr$DEQP_PVR_NATIVE_ARRAY ;;
    *) die "DEQP_PVR_NATIVE_ARRAY must be 0 or 1, not '$DEQP_PVR_NATIVE_ARRAY'" ;;
    esac
    case "${DEQP_PVR_INSTANCE_DIVISOR:-}" in
    '') ;;
    0) arm=$arm-idiv0 ;;
    1) arm=$arm-idiv1 ;;
    *) die "DEQP_PVR_INSTANCE_DIVISOR must be 0 or 1, not '$DEQP_PVR_INSTANCE_DIVISOR'" ;;
    esac
    # last: am62p-gles3-preflight.sh accepts the arms in this order only
    case "${YAKOGL_MSAA_FBO:-}" in
    '') ;;
    0 | 1) arm=$arm-msaa$YAKOGL_MSAA_FBO ;;
    *) die "YAKOGL_MSAA_FBO must be 0 or 1, not '$YAKOGL_MSAA_FBO'" ;;
    esac
    G3_BUILD=build/deqp/am62p-gles3-$H8$arm
    G3_REC=records/am62p/deqp-gles3-$H8$arm
    G3_TREE=tools/cts/am62p-gles3-tree.txt
    # The two commands' environments, built once here: the dry run prints (and
    # lists the images with) exactly the words the real run prints and runs.
    # BOARD_MUSTPASS: board.sh's tally reads the GLES2 list unless told.
    # RUN_BOUND/RETURN_BOUND: the capture must outlast the RTI watchdog's reset
    # at 600 s (docs/notes/pvr-3d-mipmap-hang.md section 8; board.sh's own
    # dEQP default 780/180 is shorter); the caller's values win.
    G3_MUSTPASS=${BOARD_MUSTPASS:-tools/cts/gles3-mustpass.txt}
    G3_RUN_BOUND=${RUN_BOUND:-900} G3_RETURN_BOUND=${RETURN_BOUND:-240}
    # (the arms always, empty when unset: am62p-deqp-images.sh reads empty as unset)
    G3_IMG_ENV=(DEQP_MODULE=gles3 "YAKOGL_MSAA_FBO=${YAKOGL_MSAA_FBO:-}" "DEQP_PVR_NATIVE_3D=${DEQP_PVR_NATIVE_3D:-}"
        "DEQP_PVR_INSTANCE_DIVISOR=${DEQP_PVR_INSTANCE_DIVISOR:-}")
    [ -z "${DEQP_PVR_NATIVE_ARRAY:-}" ] || G3_IMG_ENV+=("DEQP_PVR_NATIVE_ARRAY=$DEQP_PVR_NATIVE_ARRAY")
    [ -z "${TREE_ROWS:-}" ] || G3_IMG_ENV+=("TREE_ROWS=$TREE_ROWS")
    G3_BOARD_ENV=("BOARD_BOOT=${BOARD_BOOT:-uboot-mmc}" "BOARD_MUSTPASS=$G3_MUSTPASS"
        "RUN_BOUND=$G3_RUN_BOUND" "RETURN_BOUND=$G3_RETURN_BOUND" "TREE_IMAGE_DIR=$G3_BUILD" "TREE_TAG=$H8")
    [ -z "${TREE_ROWS:-}" ] || G3_BOARD_ENV+=("TREE_ROWS=$TREE_ROWS")
    # TREE_ROWS resumes: keep the rows already in build.out
    G3_REDIR='>'
    [ -z "${TREE_ROWS:-}" ] || G3_REDIR='>>'
    g3_img_line() { echo "board-stage.sh\$ ${G3_IMG_ENV[*]} DEQP_WORK=$1 tools/cts/am62p-deqp-images.sh $G3_TREE $G3_BUILD $H8 $G3_REDIR $G3_BUILD/build.out"; }
    g3_board_line() { echo "board-stage.sh\$ ${G3_BOARD_ENV[*]} tools/board.sh am62p tree $G3_TREE $G3_REC"; }
    if [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
        echo "board-stage.sh: am62p gles3 at $H8 (dry run: nothing is built or run)"
        echo "native 3D: ${DEQP_PVR_NATIVE_3D:-unset (-1: library default)}  instance divisors: ${DEQP_PVR_INSTANCE_DIVISOR:-unset (n: software path)}  msaa-fbo: ${YAKOGL_MSAA_FBO:-unset (y: gles3 default)}  rows: ${TREE_ROWS:-all}"
        [ -z "${DEQP_PVR_NATIVE_ARRAY:-}" ] || echo "native array: $DEQP_PVR_NATIVE_ARRAY"
        echo "run bound: $G3_RUN_BOUND s  return bound: $G3_RETURN_BOUND s  mustpass: $G3_MUSTPASS"
        g3_img_line "${GLES3_WORK:-<DEQP_WORK>-gles3}"
        # the listing scopes each row to the mustpass as the build does; a row
        # the build would refuse (or a bad TREE_ROWS) fails the dry run too
        env "${G3_IMG_ENV[@]}" tools/cts/am62p-deqp-images.sh --dry-run "$G3_TREE" "$G3_BUILD" "$H8" | sed 's/^/  /' ||
            die "the image listing failed (above): the real run would build nothing"
        g3_board_line
        exit 0
    fi
fi

# pi5 common: the labels and rows of common-tree.txt it builds and runs. GT
# alone unless PI5_COMMON_GM=1; GM is then a named gap, printed by
# pi5_gm_gap in the dry run and the real run alike (never a silent skip).
if [ "$board" = pi5 ] && [ "$what" = common ]; then
    case "${PI5_COMMON_GM:-0}" in 0 | 1) ;; *) die "PI5_COMMON_GM must be 0 or 1, not '$PI5_COMMON_GM'" ;; esac
    PI5_LABELS=() PI5_ROWS= i=0
    for l in $(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' tools/cts/common-tree.txt); do
        if [ "$l" != GM ] || [ "${PI5_COMMON_GM:-0}" = 1 ]; then
            PI5_LABELS+=("$l") PI5_ROWS=${PI5_ROWS:+$PI5_ROWS,}$i
        fi
        i=$((i + 1))
    done
    [ ${#PI5_LABELS[@]} -gt 0 ] || die "tools/cts/common-tree.txt has no row the pi5 stage builds"
    [ "${PI5_COMMON_GM:-0}" = 1 ] && PI5_ROWS=   # every row: board.sh's own TREE_ROWS unset
fi
pi5_gm_gap() {
    if [ "${PI5_COMMON_GM:-0}" = 1 ]; then
        echo "board-stage.sh: pi5 common: GM (glmark2) is built and run (PI5_COMMON_GM=1)"
    else
        echo "board-stage.sh: pi5 common: gap: GM (glmark2) is not built or run: its rpi_5 image links -Werror, but the 7.1 table samples no texture yet (P10); docs/notes/rpi5-deqp-glmark2.md section 7, item 5. PI5_COMMON_GM=1 builds and runs it"
    fi
}

# pi5: its dry run lists the images and the board.sh commands before the
# layout is read (as the x2 one below): nothing is built, no board is touched,
# no deps needed. common is the gl_test image of tools/cts/common-tree.txt
# (and glmark2 with PI5_COMMON_GM=1), deqp the dEQP-GLES2 images of
# tools/cts/pi5-full-tree.txt (stage 1: DEQP_WORK of the rpi_5 layout).
# A held console lease's file route: BOARD_CONSOLE_LOG alone reaches board.sh as
# BOARD_UART=file:<path> (board.sh pi5 reads either; an explicit BOARD_UART stays).
if [ "$board" = pi5 ] && [ -z "${BOARD_UART:-}" ] && [ -n "${BOARD_CONSOLE_LOG:-}" ]; then export BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
if [ "$board" = pi5 ] && [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
    echo "board-stage.sh: pi5 $what at $H8 (dry run: nothing is built or run)"
    [ -z "${BOARD_UART:-}" ] || echo "board-stage.sh: board.sh runs with BOARD_UART=$BOARD_UART"
    case "$what" in
    common)
        pi5_gm_gap
        echo "board-stage.sh\$ tools/cts/cts-common.sh pi5 build build/common/pi5-$H8 ${PI5_LABELS[*]}"
        tools/cts/cts-common.sh --dry-run pi5 build "build/common/pi5-$H8" "${PI5_LABELS[@]}" | sed 's/^/  /' || exit $?
        echo "board-stage.sh\$ env TREE_ROWS=$PI5_ROWS tools/cts/cts-common.sh pi5 run build/common/pi5-$H8 records/pi5/common-$H8"
        echo "  -> TREE_ROWS=$PI5_ROWS TREE_IMAGE_DIR=build/common/pi5-$H8 tools/board.sh pi5 tree tools/cts/common-tree.txt records/pi5/common-$H8 (rows: ${PI5_LABELS[*]}; the tally is not run: common-tally.py has no pi5 arm)" ;;
    deqp)
        echo "board-stage.sh\$ tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt build/deqp/pi5-$H8"
        tools/cts/pi5-deqp-images.sh --dry-run tools/cts/pi5-full-tree.txt "build/deqp/pi5-$H8" | sed 's/^/  /' || exit $?
        echo "board-stage.sh\$ TREE_IMAGE_DIR=build/deqp/pi5-$H8 tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt records/pi5/deqp-$H8" ;;
    esac
    exit 0
fi

# x2: its dry run names the X2 outputs before the layout is read (as the
# gles3 one above); nothing is built, no board is touched, no deps needed.
if [ "$board" = x2 ] && [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
    echo "board-stage.sh: x2 $what at $H8 (dry run: nothing is built; the x2 stage runs no board)"
    case "$what" in
    common)
        echo "board-stage.sh: x2 common builds the gl_test and the glmark2 image (800x600, 33 scenes; needs GLMARK2_SRC)"
        echo "board-stage.sh\$ IMX8MP_BOARD=x2 tools/cts/imx8mp-gltest-build.sh gltest-$H8 0"
        echo "  -> \$IMX8MP_OUT/x2/gltest-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")"
        echo "board-stage.sh\$ west build -p always -b armadillo_x2/mimx8ml8/a53 -d \$IMX8MP_OUT/x2/glmark2-$H8 driver/samples/zephyr/glmark2 -- -DGLMARK2_SRC=\$GLMARK2_SRC -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y"
        echo "  -> \$IMX8MP_OUT/x2/glmark2-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    deqp)
        echo "board-stage.sh\$ IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh deqp-$H8 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt"
        echo "  -> \$IMX8MP_OUT/x2/deqp-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    gles3)
        echo "board-stage.sh: x2 gles3 needs the gles3 stage 1 at \${DEQP_STAGE1_GLES3:-\$IMX8MP_OUT/deqp-stage1-gles3} (tools/cts/imx8mp-deqp-stage1.sh gles3)"
        echo "board-stage.sh\$ IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-$H8 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt"
        echo "  -> \$IMX8MP_OUT/x2/es3-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    esac
    exit 0
fi

# imx8mn: its dry run names the outputs before the layout is read, as x2's.
if [ "$board" = imx8mn ] && [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
    echo "board-stage.sh: imx8mn $what at $H8 (dry run: nothing is built; the imx8mn stage runs no board)"
    case "$what" in
    common)
        echo "board-stage.sh: imx8mn common builds the gl_test and the glmark2 image (the sample's defaults; needs GLMARK2_SRC)"
        echo "board-stage.sh\$ IMX8MP_BOARD=imx8mn tools/cts/imx8mp-gltest-build.sh gltest-$H8 0"
        echo "  -> \$IMX8MP_OUT/imx8mn/gltest-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")"
        echo "board-stage.sh\$ west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/glmark2-$H8 driver/samples/zephyr/glmark2 -- -DGLMARK2_SRC=\$GLMARK2_SRC -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y <IMX8MN_ARGS: vivante-imx8mn>"
        echo "  -> \$IMX8MP_OUT/imx8mn/glmark2-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    glmark2)
        echo "board-stage.sh: imx8mn glmark2 builds the glmark2-es2 image alone (800x600, 33 scenes, the sample's defaults; needs GLMARK2_SRC)"
        echo "board-stage.sh\$ west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/glmark2-$H8 driver/samples/zephyr/glmark2 -- -DGLMARK2_SRC=\$GLMARK2_SRC -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y <IMX8MN_ARGS: vivante-imx8mn (-DCONFIG_YAKOGL_VIVANTE_IMX8MN=y)>"
        echo "  -> \$IMX8MP_OUT/imx8mn/glmark2-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    display)
        echo "board-stage.sh: imx8mn display builds the imx8mn_display800 image (800x800 inside the HDMI mode; no GPU)"
        echo "board-stage.sh\$ west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d \$IMX8MP_OUT/imx8mn/display800-$H8 driver/samples/imx8mn_display800"
        echo "  -> \$IMX8MP_OUT/imx8mn/display800-$H8/zephyr/zephyr.bin (log: \$IMX8MP_OUT/imx8mn/display800-$H8.log)" ;;
    deqp)
        echo "board-stage.sh\$ IMX8MP_BOARD=imx8mn tools/cts/imx8mp-deqp-build.sh deqp-$H8 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt"
        echo "  -> \$IMX8MP_OUT/imx8mn/deqp-$H8/zephyr/zephyr.bin (arms WDOG1: \"gc_wdog_arm: armed\")" ;;
    esac
    exit 0
fi

# stm32mp257f-dk: the build commands, before the layout is read (common: gl_test,
# then the glmark2 image of DK_GM_*)
DK_BUILD=build/common/stm32mp257f-dk-$H8
DK_ARGS=(-DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SET_HEAD=y)
DK_SAMPLE=gl_test
DK_STAGE1=${DEQP_STAGE1_DK:-}
DK_BIN_MAX=$((34 * 1024 * 1024))   # bootfs's free space (tools/board-stm32mp2.sh header)
DK_WIN_LO=$((0xa0000000)) DK_WIN_HI=$((0xb0000000))   # the runner's load window
DK_GM_BUILD=build/common/stm32mp257f-dk-glmark2-$H8
DK_GM_ARGS=(-DYAKOGL_WERROR=ON '-DCONFIG_GLMARK2_SIZE="800x600"')   # GLMARK2_SRC joins it once known
dk_run_line() { echo "board-stage.sh: run it as one one-shot: RUN_BOUND=960 tools/board.sh stm32mp257f-dk run $DK_GM_BUILD/zephyr/zephyr.bin <logdir>"; }
if [ "$board" = stm32mp257f-dk ] && [ "$what" = deqp ]; then
    DK_BUILD=build/deqp/stm32mp257f-dk-$H8
    DK_SAMPLE=deqp
    DK_ARGS=(-DYAKOGL_WERROR=ON "-DDEQP_SRC=${DK_STAGE1:-<DEQP_STAGE1_DK>}/cts" "-DDEQP_BUILD=${DK_STAGE1:-<DEQP_STAGE1_DK>}/build"
        '-DCONFIG_DEQP_CASE="dEQP-GLES2.info.*"' "-DEXTRA_CONF_FILE=$PWD/$DK_BUILD.table.conf")
fi
if [ "$board" = stm32mp257f-dk ] && [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
    echo "board-stage.sh: stm32mp257f-dk $what at $H8 (dry run: nothing is built; the stage runs no board)"
    if [ "$what" = deqp ]; then
        echo "board-stage.sh: stage 1 at \${DEQP_STAGE1_DK} (the DK's own, -mcpu=cortex-a35; driver/samples/zephyr/deqp/README.md)"
        echo "board-stage.sh: CONFIG_DEQP_CASE_TABLE from tools/cts/imx8mp-full-tree.txt -> $DK_BUILD.table.conf"
    fi
    echo "board-stage.sh\$ west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d $DK_BUILD driver/samples/zephyr/$DK_SAMPLE -- -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=\$PWD ${DK_ARGS[*]}"
    echo "  -> $DK_BUILD/zephyr/zephyr.bin (arms OP-TEE's watchdog: \"gc_wdog_arm: armed\")"
    [ "$what" = deqp ] && echo "  limits: zephyr.bin <= $DK_BIN_MAX bytes (bootfs), footprint inside $(printf '0x%x..0x%x' $DK_WIN_LO $DK_WIN_HI) (exit 2 when broken)"
    if [ "$what" = common ]; then
        echo "board-stage.sh: stm32mp257f-dk common builds the gl_test and the glmark2 image (800x600, 33 scenes; needs GLMARK2_SRC)"
        echo "board-stage.sh\$ west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d $DK_GM_BUILD driver/samples/zephyr/glmark2 -- -DZEPHYR_MODULES=<modules> -DYAKOGL_DIR=\$PWD -DGLMARK2_SRC=\$GLMARK2_SRC ${DK_GM_ARGS[*]}"
        echo "  -> $DK_GM_BUILD/zephyr/zephyr.bin (arms OP-TEE's watchdog: \"gc_wdog_arm: armed\")"
        echo "  limits: both images' footprint inside $(printf '0x%x..0x%x' $DK_WIN_LO $DK_WIN_HI) (exit 2 when broken)"
        dk_run_line
    fi
    exit 0
fi

# every other dry run (am62p common|deqp|ms4, imx8mp, pi4): the commands, and
# stop before the layout is read. Past this point the stage copies the
# firmware header into driver/, reads the board's lease, removes stale
# one-shot images over ssh (clear_stale_once), builds and runs the board.
if [ "${BOARD_STAGE_DRY_RUN:-}" = 1 ]; then
    echo "board-stage.sh: $board $what at $H8 (dry run: nothing is built or run, no board is reached)"
    case "$board:$what" in
    *:common)
        if [ -n "$ARM_CONF" ]; then
            echo "board-stage.sh: PVR_ARM $ARM_SUFFIX: overlay $ARM_CONF (written by the real run):"
            printf '  %s\n' "${ARM_LINES[@]}"
            echo "board-stage.sh\$ env PVR_ARM_CONF=$ARM_CONF tools/cts/cts-common.sh $board build $COMMON_BUILD"
        else
            echo "board-stage.sh\$ tools/cts/cts-common.sh $board build $COMMON_BUILD"
        fi
        echo "board-stage.sh\$ tools/cts/cts-common.sh $board run $COMMON_BUILD $COMMON_REC"
        [ "$board" != reterminal ] || echo "board-stage.sh: measured on the reTerminal (a CM4), not on the Pi 4; console from RETERMINAL_CONSOLE_LOG (BOARD_UART=file:), else the reterminal-console lease; BOARD_HDMI_TIMINGS optional" ;;
    am62p:deqp)
        echo "board-stage.sh\$ tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt build/deqp/am62p-$H8 $H8 > build/deqp/am62p-$H8/build.out"
        tools/cts/am62p-deqp-images.sh --dry-run tools/cts/am62p-full-tree.txt "build/deqp/am62p-$H8" "$H8" | sed 's/^/  /' || die "the image listing failed (above)"
        echo "board-stage.sh\$ TREE_IMAGE_DIR=build/deqp/am62p-$H8 TREE_TAG=$H8 tools/board.sh am62p tree tools/cts/am62p-full-tree.txt records/am62p/deqp-$H8" ;;
    am62p:ms4)
        echo "board-stage.sh\$ tools/cts/am62p-deqp-images.sh tools/cts/am62p-ms4-tree.txt build/deqp/am62p-ms4-$H8 > build/deqp/am62p-ms4-$H8/build.out"
        tools/cts/am62p-deqp-images.sh --dry-run tools/cts/am62p-ms4-tree.txt "build/deqp/am62p-ms4-$H8" | sed 's/^/  /' || die "the image listing failed (above)"
        echo "board-stage.sh\$ TREE_IMAGE_DIR=build/deqp/am62p-ms4-$H8 tools/board.sh am62p tree tools/cts/am62p-ms4-tree.txt records/am62p/deqp-ms4-$H8" ;;
    imx8mp:deqp)
        echo "board-stage.sh\$ tools/cts/imx8mp-deqp-build.sh deqp-$H8 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt"
        echo "board-stage.sh\$ TREE_IMAGE=\$IMX8MP_OUT/deqp-$H8/zephyr/zephyr.bin tools/board.sh imx8mp tree tools/cts/imx8mp-full-tree.txt records/imx8mp/deqp-$H8" ;;
    pi4:deqp)
        echo "board-stage.sh\$ tools/cts/pi4-deqp-images.sh tools/cts/pi4-full-tree.txt build/deqp/pi4-$H8"
        echo "board-stage.sh\$ TREE_IMAGE_DIR=build/deqp/pi4-$H8 tools/board.sh pi4 tree tools/cts/pi4-full-tree.txt records/pi4/deqp-$H8" ;;
    reterminal:deqp)
        echo "board-stage.sh\$ tools/cts/pi4-deqp-images.sh tools/cts/pi4-full-tree.txt build/deqp/reterminal-$H8"
        echo "board-stage.sh\$ TREE_IMAGE_DIR=build/deqp/reterminal-$H8 tools/board.sh reterminal tree tools/cts/pi4-full-tree.txt records/reterminal/deqp-$H8 (measured on the reTerminal, a CM4)" ;;
    pi4:gles3)
        echo "board-stage.sh: pi4 gles3 needs the gles3 stage 1 at ${GLES3_WORK:-<DEQP_WORK>-gles3} (docs/es3/board-recipe-pi4.md section 2); the stage does not build it"
        p4_img_line "${GLES3_WORK:-<DEQP_WORK>-gles3}"
        p4_board_line ;;
    esac
    exit 0
fi

# the dependency layout: every entry or nothing
if ! check_deps "$layout" "$what" "$board"; then
    die "the dependency layout is incomplete on $(hostname -s) (above)"
fi
set -a
eval "$(tools/cts/deps-env.sh "$layout")"
set +a
export RUSTUP_TOOLCHAIN=${RUSTUP_TOOLCHAIN:-nightly}
# every AM62P image needs the PowerVR firmware header, which is never
# committed: copied from the layout as the CI gate copies it (gate.yml)
if [ "$board" = am62p ] && [ ! -e driver/src/fw/pvr_fw_blob.h ]; then
    mkdir -p driver/src/fw && cp "$PVR_FW_BLOB" driver/src/fw/ || die "cannot copy PVR_FW_BLOB ($PVR_FW_BLOB) to driver/src/fw/"
fi

# the board, from the leases when not given. The x2 stage touches no board
# (header): no lease, no console, no BOARD_BOOT (board.sh x2 is kexec-dev), no
# clear_stale_once (the X2 has no sudo and no /var/yakogl); its builds run
# under the build scripts' X2 selection instead.
if [ "$board" = x2 ]; then
    export IMX8MP_BOARD=x2
elif [ "$board" = imx8mn ]; then
    export IMX8MP_BOARD=imx8mn
elif [ "$board" = stm32mp257f-dk ]; then
    :   # builds only: no lease, no console, no BOARD_BOOT, no clear_stale_once
else
    ssh_var=RESOURCE_${key}_SSH
    export BOARD_HOST=${BOARD_HOST:-${!ssh_var:-}}
    [ -n "$BOARD_HOST" ] || die "no board: set BOARD_HOST, or lease target:$board ($ssh_var)"
    if [ "$board" != imx8mp ]; then
        chost=RESOURCE_${key}_CONSOLE_HOST cport=RESOURCE_${key}_CONSOLE_PORT
        # the AM62P's console file mode: BOARD_CONSOLE_LOG wins, as in board.sh
        if [ "$board" = am62p ] && [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
        # the reTerminal's: RETERMINAL_CONSOLE_LOG (or BOARD_CONSOLE_LOG) is the console file route; the leased console's MCP holds the one RFC 2217 client
        if [ "$board" = reterminal ] && [ -z "${BOARD_UART:-}" ] && [ -n "${RETERMINAL_CONSOLE_LOG:-${BOARD_CONSOLE_LOG:-}}" ]; then BOARD_UART="file:${RETERMINAL_CONSOLE_LOG:-$BOARD_CONSOLE_LOG}"; fi
        if [ -z "${BOARD_UART:-}" ] && [ -n "${!chost:-}" ] && [ -n "${!cport:-}" ]; then
            BOARD_UART=${!chost}:${!cport}
        fi
        export BOARD_UART=${BOARD_UART:-}
        [ -n "$BOARD_UART" ] || die "no console: set BOARD_UART, or lease target:$board-console ($chost, $cport)$([ "$board" = reterminal ] && echo "; holding that lease yourself (its MCP holds the one RFC 2217 client), set RETERMINAL_CONSOLE_LOG=<path> (BOARD_UART=file:<path>), the console file route")$([ "$board" = am62p ] && echo "; holding that lease yourself (its MCP holds the bridge), set BOARD_UART=file:<path> or BOARD_CONSOLE_LOG=<path>, the console file mode (tools/cts/README.md section 2e)")"
    fi
    [ "$board" = pi4 ] || [ "$board" = reterminal ] || [ "$board" = pi5 ] || export BOARD_BOOT=${BOARD_BOOT:-uboot-mmc}
    if [ "$board" = pi4 ] && [ -z "${BOARD_HDMI_TIMINGS:-}" ]; then
        die "set BOARD_HDMI_TIMINGS (the panel's hdmi_timings, tools/board.sh)"
    fi
    [ "$board" = pi4 ] || [ "$board" = reterminal ] || [ "$board" = pi5 ] || clear_stale_once   # the Pi 4 and the Pi 5 boot by tryboot: nothing is staged on its eMMC
fi
# dk_build: west build of driver/samples/zephyr/$DK_SAMPLE for the DK into
# $DK_BUILD (the common and the deqp stage); running it is
# `tools/board-stm32mp2.sh run`, a board step, never this stage.
dk_build() {
    [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
    export ZEPHYR_BASE=$ZEPHYR_WS/zephyr ZEPHYR_TOOLCHAIN_VARIANT=${ZEPHYR_TOOLCHAIN_VARIANT:-zephyr}
    DK_MODS=$(tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || die "no zephyr module list for $ZEPHYR_WS"
    mkdir -p "$(dirname "$DK_BUILD")"
    DK_REPO=$PWD
    echo "board-stage.sh\$ west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d $DK_BUILD driver/samples/zephyr/$DK_SAMPLE -- ${DK_ARGS[*]}   (log: $DK_BUILD.log)"
    (cd "$ZEPHYR_WS" && west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d "$DK_REPO/$DK_BUILD" \
        "$DK_REPO/driver/samples/zephyr/$DK_SAMPLE" -- "-DZEPHYR_MODULES=$DK_MODS" "-DYAKOGL_DIR=$DK_REPO" "${DK_ARGS[@]}") \
        > "$DK_BUILD.log" 2>&1 < /dev/null || die "DK $DK_SAMPLE image build failed ($DK_BUILD.log)" 1
    [ -s "$DK_BUILD/zephyr/zephyr.bin" ] || die "DK $DK_SAMPLE build wrote no image ($DK_BUILD.log)" 1
    grep -aqF 'gc_wdog_arm: armed' "$DK_BUILD/zephyr/zephyr.bin" ||
        die "DK image has no \"gc_wdog_arm: armed\" (the runner would refuse it): $DK_BUILD/zephyr/zephyr.bin" 1
    echo "board-stage.sh: DK image: $DK_BUILD/zephyr/zephyr.bin"
}
# dk_limits: the built image against the runner's limits (tools/board-stm32mp2.sh
# header); the first one it breaks is named and stops the stage with exit 2.
dk_limits() {
    local bin=$DK_BUILD/zephyr/zephyr.bin size
    size=$(stat -c %s "$bin")
    echo "board-stage.sh: DK image: $size bytes (limit $DK_BIN_MAX: bootfs's free space)"
    [ "$size" -le "$DK_BIN_MAX" ] ||
        die "DK dEQP image does not fit: $bin is $size bytes, over bootfs's free space of $DK_BIN_MAX (tools/board-stm32mp2.sh)"
    dk_window
}
# dk_window: the built image's allocated sections inside the runner's load window.
dk_window() {
    local elf=$DK_BUILD/zephyr/zephyr.elf lo hi
    [ -f "$elf" ] || die "DK $DK_SAMPLE build wrote no $elf: the footprint cannot be checked against the runner's window" 1
    # allocated sections: start of the lowest, end of the highest (the heap is noinit, in the footprint)
    local n name type addr off len es flags a e
    lo=$((1 << 62)) hi=0
    while read -r n name type addr off len es flags _; do
        case "$n" in "["[0-9]*"]") ;; *) continue ;; esac
        case "$flags" in *A*) ;; *) continue ;; esac
        a=$((16#$addr)) e=$((a + 16#$len))
        [ "$a" -gt 0 ] || continue
        [ "$a" -ge "$lo" ] || lo=$a
        [ "$e" -le "$hi" ] || hi=$e
    done < <(readelf -SW "$elf" | sed 's/\[ */[/')
    [ "$hi" -gt 0 ] || die "DK $DK_SAMPLE build: no allocated section in $elf" 1
    printf 'board-stage.sh: DK footprint: 0x%x..0x%x, %d MiB (runner window 0x%x..0x%x)\n' \
        "$lo" "$hi" $(((hi - lo) >> 20)) "$DK_WIN_LO" "$DK_WIN_HI"
    if [ "$lo" -lt "$DK_WIN_LO" ] || [ "$hi" -gt "$DK_WIN_HI" ]; then
        die "DK $DK_SAMPLE image does not fit: footprint $(printf '0x%x..0x%x' "$lo" "$hi") is outside the runner's load window $(printf '0x%x..0x%x' "$DK_WIN_LO" "$DK_WIN_HI")"
    fi
}
echo "board-stage.sh: $board $what at $H8 ($(git describe --always --dirty 2>/dev/null || echo unknown))"
run(){ echo "board-stage.sh\$ $*"; "$@"; }
# imx8mn_glmark2: the glmark2-es2 image of the i.MX 8M Nano EVK (the sample's defaults: 800x600, 33 scenes), the
# watchdog on, under $IMX8MP_OUT/imx8mn/; the 'common' and the 'glmark2' stage. Running it is tools/board.sh imx8mn run.
imx8mn_glmark2() {
    local gm
    gm=$IMX8MP_OUT/imx8mn/glmark2-$H8
    # the log goes beside the build directory: on a fresh IMX8MP_OUT the 'glmark2' stage is
    # the first to write there (in 'common' the gl_test build made it), as in 'display'
    mkdir -p "$IMX8MP_OUT/imx8mn" || die "cannot create $IMX8MP_OUT/imx8mn" 1
    echo "board-stage.sh\$ west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d $gm driver/samples/zephyr/glmark2   (log: $gm.log)"
    ( . tools/cts/imx8mp-env.sh && imx8mp_zephyr_env &&
      west build -p always -b "$BOARD" -d "$gm" "$YAKOGL_DIR/driver/samples/zephyr/glmark2" -- \
        -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR="$YAKOGL_DIR" -DGLMARK2_SRC="$GLMARK2_SRC" \
        -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y "${IMX8MN_ARGS[@]}" ) > "$gm.log" 2>&1 < /dev/null ||
        die "imx8mn glmark2 image build failed ($gm.log)" 1
    [ -s "$gm/zephyr/zephyr.bin" ] || die "imx8mn glmark2 build wrote no image ($gm.log)" 1
    grep -aqF 'gc_wdog_arm: armed' "$gm/zephyr/zephyr.bin" ||
        die "imx8mn glmark2 image has no \"gc_wdog_arm: armed\" (the runner would refuse it): $gm/zephyr/zephyr.bin" 1
    echo "board-stage.sh: imx8mn image: $gm/zephyr/zephyr.bin"
}
case "$what" in
common)
    if [ "$board" = stm32mp257f-dk ]; then
        dk_build   # gl_test for the DK (the sample's README)
        dk_window
        DK_BUILD=$DK_GM_BUILD DK_SAMPLE=glmark2 DK_ARGS=("-DGLMARK2_SRC=$GLMARK2_SRC" "${DK_GM_ARGS[@]}")
        dk_build
        dk_window
        dk_run_line
    elif [ "$board" = x2 ]; then
        # the common set's gl_test row for the X2 (the sweep configuration;
        # one case with SEL=n, the set with SEL=256, tools/board.sh x2 run).
        run tools/cts/imx8mp-gltest-build.sh "gltest-$H8" 0 ||
            die "X2 gl_test image build failed ($IMX8MP_OUT/x2/gltest-$H8.log)" 1
        echo "board-stage.sh: X2 image: $IMX8MP_OUT/x2/gltest-$H8/zephyr/zephyr.bin"
        # glmark2 (the sample's defaults: 800x600, 33 scenes), the watchdog on
        gm=$IMX8MP_OUT/x2/glmark2-$H8
        echo "board-stage.sh\$ west build -p always -b armadillo_x2/mimx8ml8/a53 -d $gm driver/samples/zephyr/glmark2   (log: $gm.log)"
        ( . tools/cts/imx8mp-env.sh && imx8mp_zephyr_env &&
          west build -p always -b "$BOARD" -d "$gm" "$YAKOGL_DIR/driver/samples/zephyr/glmark2" -- \
            -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR="$YAKOGL_DIR" -DGLMARK2_SRC="$GLMARK2_SRC" \
            -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y ) > "$gm.log" 2>&1 < /dev/null ||
            die "X2 glmark2 image build failed ($gm.log)" 1
        [ -s "$gm/zephyr/zephyr.bin" ] || die "X2 glmark2 build wrote no image ($gm.log)" 1
        grep -aqF 'gc_wdog_arm: armed' "$gm/zephyr/zephyr.bin" ||
            die "X2 glmark2 image has no \"gc_wdog_arm: armed\" (the runner would refuse it): $gm/zephyr/zephyr.bin" 1
        echo "board-stage.sh: X2 image: $gm/zephyr/zephyr.bin"
    elif [ "$board" = imx8mn ]; then
        # gl_test (the sweep configuration) and glmark2 for the i.MX 8M Nano EVK, under
        # $IMX8MP_OUT/imx8mn/ (imx8mp-env.sh); running them is tools/board.sh imx8mn run.
        run tools/cts/imx8mp-gltest-build.sh "gltest-$H8" 0 ||
            die "imx8mn gl_test image build failed ($IMX8MP_OUT/imx8mn/gltest-$H8.log)" 1
        echo "board-stage.sh: imx8mn image: $IMX8MP_OUT/imx8mn/gltest-$H8/zephyr/zephyr.bin"
        imx8mn_glmark2
    elif [ "$board" = pi5 ]; then
        # GT (GM only with PI5_COMMON_GM=1, else its gap is named); the run
        # takes only the built rows (TREE_ROWS, empty: every row)
        pi5_gm_gap
        run tools/cts/cts-common.sh pi5 build "build/common/pi5-$H8" "${PI5_LABELS[@]}" || die "common build failed" 1
        run env "TREE_ROWS=$PI5_ROWS" tools/cts/cts-common.sh pi5 run "build/common/pi5-$H8" "records/pi5/common-$H8" || die "common run failed" 1
        dated_record "records/pi5/common-$H8" || die "dated record of records/pi5/common-$H8 failed" 1
        [ "${PI5_COMMON_GM:-0}" = 1 ] || pi5_gm_gap
    else
        if [ -n "$ARM_CONF" ]; then
            mkdir -p "$COMMON_BUILD" "$COMMON_REC" || die "cannot create $COMMON_BUILD, $COMMON_REC" 1
            printf '%s\n' "${ARM_LINES[@]}" > "$ARM_CONF" || die "cannot write $ARM_CONF" 1
            {
                echo "commit $H8 ($(git describe --always --dirty 2>/dev/null || echo unknown))"
                echo "PVR_ARM=$PVR_ARM"
                echo "overlay $ARM_CONF:"
                printf '  %s\n' "${ARM_LINES[@]}"
            } >> "$COMMON_REC/stage-notes.txt"
            run env "PVR_ARM_CONF=$ARM_CONF" tools/cts/cts-common.sh "$board" build "$COMMON_BUILD" || die "common build failed" 1
        else
            run tools/cts/cts-common.sh "$board" build "$COMMON_BUILD" || die "common build failed" 1
        fi
        run tools/cts/cts-common.sh "$board" run "$COMMON_BUILD" "$COMMON_REC" || die "common run failed" 1
        dated_record "$COMMON_REC" || die "dated record of $COMMON_REC failed" 1
    fi
    ;;
glmark2)
    imx8mn_glmark2
    ;;
display)
    # the imx8mn_display800 sample: no GPU (its prj.conf switches the Vivante driver off), so no IMX8MN_ARGS and no
    # watchdog marker; the board is imx8mp-env.sh's imx8mn selection. Running it is a board session.
    dd=$IMX8MP_OUT/imx8mn/display800-$H8
    mkdir -p "$IMX8MP_OUT/imx8mn" || die "cannot create $IMX8MP_OUT/imx8mn" 1
    echo "board-stage.sh\$ west build -p always -b imx8m_nano_evk/mimx8mn6/a53 -d $dd driver/samples/imx8mn_display800   (log: $dd.log)"
    ( . tools/cts/imx8mp-env.sh && imx8mp_zephyr_env &&
      west build -p always -b "$BOARD" -d "$dd" "$YAKOGL_DIR/driver/samples/imx8mn_display800" -- \
        -DZEPHYR_MODULES="$ZEPHYR_MODULES" -DYAKOGL_DIR="$YAKOGL_DIR" ) > "$dd.log" 2>&1 < /dev/null ||
        die "imx8mn display800 image build failed ($dd.log)" 1
    [ -s "$dd/zephyr/zephyr.bin" ] || die "imx8mn display800 build wrote no image ($dd.log)" 1
    echo "board-stage.sh: imx8mn image: $dd/zephyr/zephyr.bin"
    ;;
deqp)
    case "$board" in
    stm32mp257f-dk)
        # the whole dEQP-GLES2 table as one image (the x2 shape), from the DK's own stage 1
        [ -f "$DK_STAGE1/build/modules/gles2/libdeqp-gles2-package.a" ] ||
            die "no stage 1 for the DK at '$DK_STAGE1': set DEQP_STAGE1_DK to the -mcpu=cortex-a35 stage 1 (driver/samples/zephyr/deqp/README.md)"
        mkdir -p "$(dirname "$DK_BUILD")"
        printf 'CONFIG_DEQP_CASE_TABLE="%s"\n' "$(grep -vE '^[[:space:]]*(#|$)' tools/cts/imx8mp-full-tree.txt | paste -sd';' -)" > "$DK_BUILD.table.conf"
        unset DEQP_GL_CONFIG_NAME
        dk_build
        dk_limits
        echo "board-stage.sh: DK dEQP image fits the runner; running it is tools/board-stm32mp2.sh run (RUN_BOUND=600 or more)"
        ;;
    x2)
        # the whole dEQP-GLES2 tree as one table image (29 rows, selector i);
        # running it is `TREE_IMAGE=$IMX8MP_OUT/x2/deqp-$H8/zephyr/zephyr.bin
        # tools/board.sh x2 tree` -- a board step, never this stage.
        run tools/cts/imx8mp-deqp-build.sh "deqp-$H8" 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt ||
            die "X2 dEQP image build failed ($IMX8MP_OUT/x2/deqp-$H8.log)" 1
        echo "board-stage.sh: X2 image: $IMX8MP_OUT/x2/deqp-$H8/zephyr/zephyr.bin"
        ;;
    imx8mn)
        # the whole dEQP-GLES2 tree as one table image (the x2 shape), the i.MX8MP's table
        run tools/cts/imx8mp-deqp-build.sh "deqp-$H8" 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt ||
            die "imx8mn dEQP image build failed ($IMX8MP_OUT/imx8mn/deqp-$H8.log)" 1
        echo "board-stage.sh: imx8mn image: $IMX8MP_OUT/imx8mn/deqp-$H8/zephyr/zephyr.bin"
        ;;
    pi5)
        run tools/cts/pi5-deqp-images.sh tools/cts/pi5-full-tree.txt "build/deqp/pi5-$H8" || die "dEQP image build failed" 1
        TREE_IMAGE_DIR=build/deqp/pi5-$H8 \
            run tools/board.sh pi5 tree tools/cts/pi5-full-tree.txt "records/pi5/deqp-$H8" || die "dEQP tree failed" 1
            lossy_check "records/pi5/deqp-$H8"
        ;;
    am62p)
        mkdir -p "build/deqp/am62p-$H8"
        echo "board-stage.sh\$ tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt build/deqp/am62p-$H8 $H8 > build/deqp/am62p-$H8/build.out"
        tools/cts/am62p-deqp-images.sh tools/cts/am62p-full-tree.txt "build/deqp/am62p-$H8" "$H8" > "build/deqp/am62p-$H8/build.out" 2>&1 ||
            die "dEQP image build failed (build/deqp/am62p-$H8/build.out)" 1
        TREE_IMAGE_DIR=build/deqp/am62p-$H8 TREE_TAG=$H8 \
            run tools/board.sh am62p tree tools/cts/am62p-full-tree.txt "records/am62p/deqp-$H8" || die "dEQP tree failed" 1
            lossy_check "records/am62p/deqp-$H8"
        ;;
    imx8mp)
        run tools/cts/imx8mp-deqp-build.sh "deqp-$H8" 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt ||
            die "dEQP image build failed" 1
        TREE_IMAGE=$IMX8MP_OUT/deqp-$H8/zephyr/zephyr.bin \
            run tools/board.sh imx8mp tree tools/cts/imx8mp-full-tree.txt "records/imx8mp/deqp-$H8" || die "dEQP tree failed" 1
            lossy_check "records/imx8mp/deqp-$H8"
        ;;
    pi4)
        run tools/cts/pi4-deqp-images.sh tools/cts/pi4-full-tree.txt "build/deqp/pi4-$H8" || die "dEQP image build failed" 1
        TREE_IMAGE_DIR=build/deqp/pi4-$H8 \
            run tools/board.sh pi4 tree tools/cts/pi4-full-tree.txt "records/pi4/deqp-$H8" || die "dEQP tree failed" 1
            lossy_check "records/pi4/deqp-$H8"
        ;;
    reterminal)
        # the Pi 4's images and table; BOARD_HDMI_TIMINGS is optional here (docs/notes/reterminal-cm4.md)
        run tools/cts/pi4-deqp-images.sh tools/cts/pi4-full-tree.txt "build/deqp/reterminal-$H8" || die "dEQP image build failed" 1
        TREE_IMAGE_DIR=build/deqp/reterminal-$H8 \
            run tools/board.sh reterminal tree tools/cts/pi4-full-tree.txt "records/reterminal/deqp-$H8" || die "dEQP tree failed" 1
            lossy_check "records/reterminal/deqp-$H8"
        ;;
    esac
    ;;
ms4)
    mkdir -p "build/deqp/am62p-ms4-$H8"
    echo "board-stage.sh\$ tools/cts/am62p-deqp-images.sh tools/cts/am62p-ms4-tree.txt build/deqp/am62p-ms4-$H8 > build/deqp/am62p-ms4-$H8/build.out"
    tools/cts/am62p-deqp-images.sh tools/cts/am62p-ms4-tree.txt "build/deqp/am62p-ms4-$H8" > "build/deqp/am62p-ms4-$H8/build.out" 2>&1 ||
        die "ms4 image build failed (build/deqp/am62p-ms4-$H8/build.out)" 1
    TREE_IMAGE_DIR=build/deqp/am62p-ms4-$H8 \
        run tools/board.sh am62p tree tools/cts/am62p-ms4-tree.txt "records/am62p/deqp-ms4-$H8" || die "ms4 tree failed" 1
        lossy_check "records/am62p/deqp-ms4-$H8"
    ;;
gles3)
    if [ "$board" = x2 ]; then
        # the whole GLES3 mustpass as one table image (133 rows, selector i);
        # running it is `TREE_IMAGE=$IMX8MP_OUT/x2/es3-$H8/zephyr/zephyr.bin
        # tools/board.sh x2 tree tools/cts/imx8mp-gles3-tree.txt <dir>` -- a
        # board step, never this stage. The stage 1 is the one --gles3 takes.
        X2_S1=${DEQP_STAGE1_GLES3:-$IMX8MP_OUT/deqp-stage1-gles3}
        [ -f "$X2_S1/build/modules/gles3/libdeqp-gles3-package.a" ] ||
            die "no gles3 stage 1 at $X2_S1 (tools/cts/imx8mp-deqp-stage1.sh gles3, or set DEQP_STAGE1_GLES3)"
        run tools/cts/imx8mp-deqp-build.sh --gles3 "es3-$H8" 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt ||
            die "X2 dEQP-GLES3 image build failed ($IMX8MP_OUT/x2/es3-$H8.log)" 1
        echo "board-stage.sh: X2 image: $IMX8MP_OUT/x2/es3-$H8/zephyr/zephyr.bin"
        echo "board-stage.sh: $board $what at $H8 done"
        exit 0
    fi
    if [ "$board" = pi4 ]; then
        # the gles3 stage 1 (not built here), the images, the tree on the board
        P4_WORK=${GLES3_WORK:-${DEQP_WORK%/}-gles3}
        [ -f "$P4_WORK/build/modules/gles3/libdeqp-gles3-package.a" ] && [ -d "$P4_WORK/cts" ] ||
            die "no complete gles3 stage 1 at $P4_WORK (no build/modules/gles3/libdeqp-gles3-package.a or cts/): build it as docs/es3/board-recipe-pi4.md section 2 says, or set GLES3_WORK"
        mkdir -p "$P4_BUILD" "$P4_REC"
        p4_img_line "$P4_WORK"
        env "${P4_IMG_ENV[@]}" DEQP_WORK="$P4_WORK" tools/cts/pi4-deqp-images.sh "$P4_TREE" "$P4_BUILD" || die "dEQP-GLES3 image build failed" 1
        p4_board_line
        env "${P4_BOARD_ENV[@]}" tools/board.sh pi4 tree "$P4_TREE" "$P4_REC" || die "dEQP-GLES3 tree failed" 1
        lossy_check "$P4_REC"
        echo "board-stage.sh: $board $what at $H8 done"
        exit 0
    fi
    # the gles3 stage 1: GLES3_WORK, else beside the GLES2 one's path (the
    # GLES2 tree itself is not read and need not exist)
    G3_WORK=${GLES3_WORK:-${DEQP_WORK%/}-gles3}
    if [ ! -f "$G3_WORK/build/modules/gles3/libdeqp-gles3-package.a" ]; then
        G3_CTS=${CTS:-$(dirname "$DEQP_WORK")/VK-GL-CTS}
        [ -d "$G3_CTS" ] || die "no VK-GL-CTS at $G3_CTS for the gles3 stage 1 (clone it at the commit and fetch its external sources as DEQP_WORK's build in tools/cts/deps.toml does, or set CTS=)"
        [ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
        echo "board-stage.sh: building the gles3 stage 1 in $G3_WORK"
        (
            export ZEPHYR_BASE=$ZEPHYR_WS/zephyr ZEPHYR_TOOLCHAIN_VARIANT=${ZEPHYR_TOOLCHAIN_VARIANT:-zephyr}
            ZEPHYR_MODULES=$(tools/cts/zephyr-modules.sh "$ZEPHYR_WS") || exit 1
            export ZEPHYR_MODULES CFLAGS=-O2 CXXFLAGS=-O2   # as DEQP_WORK's build (deps.toml)
            CTS=$G3_CTS WORK=$G3_WORK MODULE=gles3 run tools/cts/cts-build-zephyr.sh
        ) || { rm -rf "$G3_WORK"; die "gles3 stage 1 build failed" 1; }
    else
        echo "board-stage.sh: reusing the gles3 stage 1 in $G3_WORK"
    fi
    mkdir -p "$G3_BUILD" "$G3_REC"
    {
        echo "commit $H8 ($(git describe --always --dirty 2>/dev/null || echo unknown))"
        echo "DEQP_PVR_NATIVE_3D=${DEQP_PVR_NATIVE_3D:-unset (-1: library default)}"
        [ -z "${DEQP_PVR_NATIVE_ARRAY:-}" ] || echo "DEQP_PVR_NATIVE_ARRAY=$DEQP_PVR_NATIVE_ARRAY"
        echo "DEQP_PVR_INSTANCE_DIVISOR=${DEQP_PVR_INSTANCE_DIVISOR:-unset (n: software path)}"
        echo "YAKOGL_MSAA_FBO=${YAKOGL_MSAA_FBO:-unset (y: gles3 default)}"
        echo "TREE_ROWS=${TREE_ROWS:-all}"
        echo "RUN_BOUND=$G3_RUN_BOUND RETURN_BOUND=$G3_RETURN_BOUND BOARD_MUSTPASS=$G3_MUSTPASS"
        echo "gles3 stage 1: $G3_WORK"
    } >> "$G3_REC/stage-notes.txt"
    g3_img_line "$G3_WORK"
    if [ "$G3_REDIR" = '>>' ]; then
        env "${G3_IMG_ENV[@]}" DEQP_WORK="$G3_WORK" tools/cts/am62p-deqp-images.sh "$G3_TREE" "$G3_BUILD" "$H8" >> "$G3_BUILD/build.out" 2>&1
    else
        env "${G3_IMG_ENV[@]}" DEQP_WORK="$G3_WORK" tools/cts/am62p-deqp-images.sh "$G3_TREE" "$G3_BUILD" "$H8" > "$G3_BUILD/build.out" 2>&1
    fi || die "gles3 image build failed ($G3_BUILD/build.out)" 1
    g3_board_line
    env "${G3_BOARD_ENV[@]}" tools/board.sh am62p tree "$G3_TREE" "$G3_REC" || die "gles3 tree failed" 1
    lossy_check "$G3_REC"
    ;;
esac
echo "board-stage.sh: $board $what at $H8 done"
