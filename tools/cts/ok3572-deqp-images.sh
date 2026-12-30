#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Stage 2 of dEQP on Zephyr, Forlinx OK3572-C (RK3572, Mali-G310): ONE image
# (base) per tree and kind for every "# image <LABEL>:" row of a table
# (tools/cts/mali-gles2-tree.txt, the NanoPC-T6's rows, which the Verdin
# iMX95's G310 runs too), and per row a copy of it whose case slot holds the
# row's filter: the T6 mechanism of tools/cts/t6-deqp-images.sh (issue
# #31196: one cmake and ninja build per row was most of a tree session's
# time). The base image is built by tools/cts/deqp-tree-images.sh (its header
# says the environment) with the board ok3572_c and a one-row table, label
# base, filter dEQP-GLES2.info.* for an unwritten slot; the slot is Kconfig
# DEQP_CASE_SLOT of driver/samples/zephyr/deqp, turned on with its room
# (CONFIG_DEQP_CASE_SLOT_SIZE) in boards/ok3572_c.conf; tools/cts/mp2-deqp-slot.py
# writes it and reads it back. Stage 1 is
# `tools/cts/deps-env.sh --build DEQP_WORK --board ok3572_c`.
#
# What a build writes in <img-dir>:
#   base/, base.built, base.log   the one image (the builder's directory, its
#               .built line and log). A base/ whose base.built says rc=0 and
#               whose zephyr.bin has the sha256 recorded there is reused: a
#               later selective call into the same directory writes only its
#               rows. Its build string (base.built's build=, git describe of
#               the checkout at cmake time) must name this checkout's HEAD,
#               else the image counts as not built (rc=wrong_build).
#   <LABEL>/zephyr/zephyr.bin    the row's image: base's with the row's filter
#               in the slot, read back by mp2-deqp-slot.py; <LABEL>/build.ninja
#               and <LABEL>/zephyr/.config are links to base's. An existing
#               <LABEL>/ is refused (rc=exists), never reused.
#   <LABEL>.built, <LABEL>.log   "<LABEL> rc=<rc> sha256=<row image> build=<the
#               base image's build string>", the builder's form (board.sh's
#               tree waits for it); the log is mp2-deqp-slot.py's. rc is 0,
#               slot (the write failed: the log says why), exists, no_image,
#               no_base (the base image was not built; every selected row gets
#               it) or stopped (a row after a failed one, without --keep-going).
#   COMMIT      the full hash of this checkout's HEAD. A directory whose COMMIT
#               names another commit is refused, exit 2 ("use a fresh
#               directory"): images of two commits never mix.
# Refused before anything is built, exit 2: an unknown LABEL, a row with cmake
# arguments of its own (a "(with ...)" marker: one image serves every row), a
# row labelled base, and a row whose filter does not fit the slot (its room
# read from boards/ok3572_c.conf): a filter is never cut. Exit 1: the base
# image or a row was not written (named on stderr).
#
# --dry-run builds and writes nothing and needs no environment: a line saying
# so, the base image's line ("base <filter>" and the cmake arguments beyond
# the common ones, as the builder's --dry-run prints them, then its build
# line; or that a built base/ is reused), and per row "<LABEL> <filter>"
# followed by its slot write.
#
#   tools/cts/ok3572-deqp-images.sh [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
#   tools/cts/ok3572-deqp-images.sh --run [--dry-run] [--chain [--batch N]] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]
#   tools/cts/ok3572-deqp-images.sh --merge <out.tsv> <records-dir>...
#   MALI_SHADER_NIR=0 tools/cts/ok3572-deqp-images.sh ...   (the old walks' image, below)
#   DEQP_MS4=1 tools/cts/ok3572-deqp-images.sh tools/cts/ok3572-ms4-tree.txt ...   (the multisample image, below)
#   tools/cts/ok3572-deqp-images.sh --help
#
# The slice of a run: tools/cts/ok3572-tree-slice.py (its header). No board,
# no toolchain: tools/cts/ok3572-tree-selftest.sh.
#
# The shader NIR path is the default of every Mali image (zephyr/Kconfig
# YAKOGL_MALI_SHADER_NIR, default y; issue #11251). The old walks alone are
# the opt-in measurement image (the same switch as
# tools/cts/t6-deqp-images.sh): MALI_SHADER_NIR=0 in the environment of the
# build (and of --dry-run) builds the images with
# driver/samples/zephyr/deqp/old-walks.conf, i.e.
# CONFIG_YAKOGL_MALI_SHADER_NIR=n (the crate's mali-old-walks feature); the
# builder adds it to -DEXTRA_CONF_FILE. Unset or 1: the default image (the
# shader NIR path); any other value: exit 2. The image's resolved .config
# decides what it is, not the switch: after a build
# <img-dir>/base/zephyr/.config must say CONFIG_YAKOGL_MALI_SHADER_NIR=y
# exactly when the switch is not 0, else the base image counts as not built
# (base.built says rc=wrong_nir, every row rc=no_base, the exit is 1).
# An <img-dir> whose images were built the other way is refused, exit 2 ("use
# a fresh directory"): the images of one directory are all of one kind.
# --run reads the .config files (base's and the rows' links to it) and
# writes <out-dir>/rows-file.txt (the <table>, relative to the checkout, which
# tools/cts/ok3572-tree-slice.py names in the slice's scope line) and
# <out-dir>/image-variant.txt:
# variant= and CONFIG_YAKOGL_MALI_SHADER_NIR=y for the default images,
# variant=oldwalks and =n for the old walks' ones (=unknown, variant=, when no
# image has a .config); it prints which image it runs. A resume into an
# <out-dir> whose image-variant.txt says another variant is refused, exit 2.
# tools/cts/ok3572-tree-slice.py reads that file and gives the slice
# variant=oldwalks (tools/cts/log/README.md: a variant is never mixed into the
# default state); name such a slice ...-<part>-<sha8>-oldwalks. Records
# written while the path was opt-in say variant=snir for its image (slices
# ...-<part>-<sha8>-snir); the slice tool still reads them as they are.
# The multisample image (opt-in): dEQP-GLES2.functional.multisample.* needs the
# 4x multisampled EGL config (dEQP's --deqp-gl-config-name=rgba8888d24s8ms4);
# on the default config its cases report NotSupported ("No multisample
# buffers"). The config is a build-time Kconfig (CONFIG_DEQP_GL_CONFIG_NAME),
# so it is an image of its own: DEQP_MS4=1 in the environment of the build
# builds the base image with driver/samples/zephyr/deqp/ms4.conf, for the
# table tools/cts/ok3572-ms4-tree.txt (one row, MS4). Unset or 0: the default
# images, whose config name is empty; any other value: exit 2. The base
# image's resolved .config decides what it is: it must say
# CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4" exactly when the switch is 1,
# else the base counts as not built (rc=wrong_ms4); an <img-dir> whose base
# is of the other kind is refused, exit 2. The Mali back end draws a 4x
# window surface with depth and stencil (src/mali/frame.rs, hooks.rs
# window_msaa), so no further switch is needed.
# --run also reads the config from those .config files and writes
# <out-dir>/image-gl-config.txt: CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"
# for the multisample image, ="" for a single-sampled one (no file when no
# image has a .config). tools/cts/ok3572-tree-slice.py names the multisample
# config in the slice's scope line from it; a directory without the file is a
# single-sampled image. Images of both kinds in one <img-dir>, or a resume into
# an <out-dir> whose file names the other config, are refused, exit 2.
HERE=$(cd "$(dirname "$0")" && pwd)
BUILDER=${OK3572_DEQP_BUILDER:-$HERE/deqp-tree-images.sh}
case "${MALI_SHADER_NIR:-1}" in
0 | 1) ;;
*) echo "ok3572-deqp-images: MALI_SHADER_NIR='$MALI_SHADER_NIR': 0 (the images with old-walks.conf) or 1/unset (the default images)" >&2; exit 2 ;;
esac
# ok_nir_of IMGDIR: y, n, unknown (no image has a .config) or mixed:
# CONFIG_YAKOGL_MALI_SHADER_NIR of the images IMGDIR/<LABEL>/zephyr/.config
ok_nir_of() {
	local c ny=0 nn=0
	for c in "$1"/*/zephyr/.config; do
		[ -f "$c" ] || continue
		if grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$c"; then ny=1; else nn=1; fi
	done
	if [ $ny = 1 ] && [ $nn = 1 ]; then echo mixed
	elif [ $ny = 1 ]; then echo y
	elif [ $nn = 1 ]; then echo n
	else echo unknown
	fi
}
# ok_nir_want: n when the switch asks for the old walks' image, else y
ok_nir_want() { [ "${MALI_SHADER_NIR:-1}" = 0 ] && echo n || echo y; }
# ok_variant_lines STATE: image-variant.txt's key lines for an ok_nir_of state
ok_variant_lines() {
	printf 'variant=%s\nCONFIG_YAKOGL_MALI_SHADER_NIR=%s\n' "$([ "$1" = n ] && echo oldwalks)" "$1"
}
# ok_ms4_of IMGDIR: y, n, unknown or mixed, as ok_nir_of: the multisample
# config in the images' .config
ok_ms4_of() {
	local c ny=0 nn=0
	for c in "$1"/*/zephyr/.config; do
		[ -f "$c" ] || continue
		if grep -qx 'CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"' "$c"; then ny=1; else nn=1; fi
	done
	if [ $ny = 1 ] && [ $nn = 1 ]; then echo mixed
	elif [ $ny = 1 ]; then echo y
	elif [ $nn = 1 ]; then echo n
	else echo unknown
	fi
}
# ok_gl_config_line STATE: image-gl-config.txt's key line for y or n
ok_gl_config_line() {
	printf 'CONFIG_DEQP_GL_CONFIG_NAME="%s"\n' "$([ "$1" = y ] && echo rgba8888d24s8ms4)"
}
# ---- --run: the tree on the board, one U-Boot cycle per row -------------------
#
#   tools/cts/ok3572-deqp-images.sh --run [--dry-run] [--chain [--batch N]] <table> <img-dir> [<out-dir>]
#
# --run runs the images of <img-dir> (built by this script from <table>:
# <img-dir>/<LABEL>/zephyr/zephyr.bin) on the OK3572-C, one row after the
# other, each one `tools/board.sh ok3572-c run <image> <out-dir> <LABEL>`:
# the image staged on /userdata, read back, Linux's reboot, the typed
# one-shot at U-Boot's prompt (go, or reset), the image's run, Linux back
# from a new boot, the staged file removed (board.sh's header; every limit of
# that route is board.sh's own: only /userdata is written, nothing is stored
# in U-Boot's environment, every path ends in go or reset). The rows are the
# builder's own --dry-run of <table>, in the table's order. <out-dir> is the
# tree's record directory, default $OK3572_RECORDS, else
# records/ok3572-c/<table's name without .txt> of this checkout (gitignored);
# each row's run directory in it is board.sh's
# <YYYYMMDD-HHMM>-<LABEL>-<sha8> (sha8: the image's sha256). Any other
# directory must lie outside every checkout, or be one git ignores (the
# record holds the board's console). It is resumable: a row whose run
# directory for the same image has an INDEX.txt is skipped, so the same
# command after a stop goes on from the first row not yet run. A row with no
# image (not built) is named and left. --dry-run passes board.sh's --dry-run
# per row (nothing touches the board, nothing is written). Everything comes
# from the environment, by name; no value is printed or written:
#
#   The board: BOARD_HOST (user@host), else RESOURCE_OK3572_C_SSH, the lease
#   of resource:ok3572-c.
#   The console: BOARD_UART, as board.sh takes it: host:port of the
#   console's bridge (raw TCP) or a local device (the helper types the
#   route itself, unattended), or file:<path> when the farm's serial server
#   holds the bridge (docs/notes/ok3572-c-uboot-route.md, "When the farm's
#   serial server holds the bridge"): then each row waits for the session
#   agent to stop the autoboot and type that row's <run-dir>/typed-lines.txt
#   through the server, and to append the console to the file; this script
#   names each row's run directory as the row starts. Without BOARD_UART:
#   exit 2.
#
# After every row tools/cts/ok3572_tree_row.py reads the row's console
# (console.txt; in pstore mode, OK3572_IMAGE_CONSOLE=pstore, image-console.txt
# when the serial copy lacks the image's output) and writes <run-dir>/console-row.txt, the header and one line
# "<label> <status> <seconds> <P/F/NS/W> <exit line>"; the statuses are
# t6-console-row.py's: done (the image's own PSCI reset), reset (WDT0, a fatal
# error, the board starting again before the end), hang, noboot (no line of
# the image), console-lost (the board came back into Linux, meta.txt back=1,
# and the capture has no start or no end: U-Boot not stopped, board.sh's
# no_prompt, is one). At the end <out-dir>/console-rows.tsv holds one such
# line per row of <out-dir>/tree.txt with a run directory (its newest), and
# one line is printed: "ok3572-deqp-images: --run: console: N of M rows:
# done D, reset R, hang H, console-lost X, noboot B, not run L".
#
# board.sh's exit code per row: 0 (done) and 4 (its verdict is not done: a
# dEQP row that failed cases, a prompt not reached) go on to the next row;
# any other stops the tree at that row: 5 (Linux did not come back from a new
# boot: NEEDS-PERSON, nothing more is sent to the board), 3 (refused before
# the reboot: the console busy, the board not answering), 2 (refused: usage,
# a leftover stage). <out-dir>/INCOMPLETE.txt then says at which row and why,
# the rows incomplete (run, the board not back: their run directories) and
# the rows left, and the command that resumes; the same lines go to stdout and
# the exit code is board.sh's. A row recorded incomplete is skipped by the
# resume (it has its INDEX.txt): to run it again, move its run directory out
# of <out-dir> first. A tree that ends with no incomplete row and no row left
# removes INCOMPLETE.txt and prints "the tree is complete" (exit 0); one that
# went through every row but left some unfinished (no image, or recorded
# incomplete) writes INCOMPLETE.txt and exits 1. Every
# board.sh line is also kept in <out-dir>/run-<date>.log. OK3572_BOARD_SH
# replaces tools/board.sh and OK3572_DEQP_BUILDER the builder (the self-test's
# seams).
#
# Rerunning only some rows (use a new <out-dir>: a row with an INDEX.txt there
# is skipped):
#   --rows FILE            the rows named in FILE: one label per line, the
#                          first field of a line (a console-rows.tsv works);
#                          blank lines, # lines and the header 'label' are
#                          ignored. A label that is not a row of the table: exit 2.
#   --rerun-lost-of DIR    the rows with status console-lost or noboot in
#                          DIR/console-rows.tsv (an earlier records
#                          directory); none: exit 2.
#
# Chaining the rows (--chain): one Linux boot for many rows instead of one per
# row. Each row of the per-row --run reboots Linux before and after its image,
# and in the first dEQP sessions on the board nearly all of a row's board
# time went to Linux going down and coming up, not to the tests (the
# records of those sessions, board.sh's back_after). --chain hands the rows
# still to run (no record yet; built) to `tools/board.sh ok3572-c chain
# <out-dir> <image> <label>...` (board.sh's header and "ok3572-c chain" above cmd_chain): every
# image staged on /userdata and read back in one Linux session, one reboot,
# the rows typed one after the other at U-Boot's prompt (each image's PSCI
# reset brings the prompt back for the next row), Linux once at the end and
# the stage removed. The limits are the per-row route's: only /userdata
# written, nothing stored in U-Boot, every typed path ends in go or reset.
# --batch N chains at most N rows at a time (default: all the rows left);
# board.sh refuses a chain whose images do not fit /userdata's free space
# (rc 2: a smaller --batch). Each row keeps the per-row run directory, so
# console-row.txt, console-rows.tsv, INCOMPLETE.txt, the resume and
# tools/cts/ok3572-tree-slice.py are the same. A chain that ends before its
# last row (a row not ended by its own end line: Linux boots, rc 0 or 4) is
# followed by the next chain from the first row without a record; rc 5, 3 or
# 2 stops the tree as for a row. In the file mode the session agent types
# each row's <run-dir>/typed-lines.txt as board.sh names the row's directory
# (one row after the other, in one console session). The per-row --run
# stays the default and the fallback; the same command with or without
# --chain resumes either.
#
# Merging a rerun into the earlier run's per-case results:
#   tools/cts/ok3572-deqp-images.sh --merge <out.tsv> <earlier-records-dir> <rerun-dir>...
# is t6-console-row.py's --merge through ok3572_tree_row.py (the OK3572-C's
# lines). The slice of the records: tools/cts/ok3572-tree-slice.py.
OK_TAG="ok3572-deqp-images: --run:"

ok_run() {
	local dry=0 a pos=() table img out repo p log rc=0 rowsf= lostof= want=() prev= labels=() lab im st rd n chain=0 batch=
	for a in "$@"; do
		case "$prev" in
		--rows) rowsf=$a; prev=; continue ;;
		--rerun-lost-of) lostof=$a; prev=; continue ;;
		--batch) batch=$a; prev=; continue ;;
		esac
		case "$a" in
		--dry-run) dry=1 ;;
		--chain) chain=1 ;;
		--rows | --rerun-lost-of | --batch) prev=$a ;;
		-*) echo "$OK_TAG unknown option $a" >&2; return 2 ;;
		*) pos+=("$a") ;;
		esac
	done
	rdie() { echo "$OK_TAG $*" >&2; exit 2; }
	[ -z "$prev" ] || rdie "$prev needs an argument"
	[ -z "$rowsf" ] || [ -z "$lostof" ] || rdie "--rows and --rerun-lost-of are two ways to name the rows: give one"
	[ -z "$batch" ] || [ "$chain" = 1 ] || rdie "--batch is --chain's (the rows chained at a time)"
	[ -z "$batch" ] || [[ $batch =~ ^[1-9][0-9]*$ ]] || rdie "--batch needs a number of rows (1 or more)"
	repo=$(cd "$HERE/../.." && pwd)
	if [ ${#pos[@]} = 2 ]; then
		p=${pos[0]##*/}
		pos+=("${OK3572_RECORDS:-$repo/records/ok3572-c/${p%.txt}}")
	fi
	[ ${#pos[@]} = 3 ] || rdie "usage: $0 --run [--dry-run] [--chain [--batch N]] [--rows FILE | --rerun-lost-of DIR] <table> <img-dir> [<out-dir>]"
	table=${pos[0]} img=${pos[1]} out=${pos[2]}
	[ -f "$table" ] || rdie "no table $table"
	[ -d "$img" ] || rdie "no image directory $img (build it first: $0 $table $img)"
	# the rows: the builder's own resolver, in the table's order
	mapfile -t labels < <("$BUILDER" ok3572_c --dry-run "$table" "$img" | cut -d' ' -f1)
	[ ${#labels[@]} != 0 ] || rdie "no row of $table resolved (the builder's message is above)"
	if [ -n "$rowsf" ]; then
		[ -f "$rowsf" ] || rdie "no row list $rowsf"
		mapfile -t want < <(sed -e 's/\r$//' "$rowsf" | awk 'NF && $1 !~ /^#/ && $1 != "label" {print $1}')
		[ ${#want[@]} != 0 ] || rdie "no row named in $rowsf"
	elif [ -n "$lostof" ]; then
		[ -f "$lostof/console-rows.tsv" ] || rdie "no $lostof/console-rows.tsv (the earlier run's verdicts)"
		mapfile -t want < <(awk -F'\t' 'NR > 1 && ($2 == "console-lost" || $2 == "noboot") {print $1}' "$lostof/console-rows.tsv")
		[ ${#want[@]} != 0 ] || rdie "$lostof/console-rows.tsv has no console-lost or noboot row: nothing to rerun"
	fi
	if [ -n "$rowsf$lostof" ]; then
		for a in "${want[@]}"; do
			grep -qxF -- "$a" <<<"$(printf '%s\n' "${labels[@]}")" || rdie "row $a is not a row of $table"
		done
		local cutl=()
		for lab in "${labels[@]}"; do
			grep -qxF -- "$lab" <<<"$(printf '%s\n' "${want[@]}")" && cutl+=("$lab")
		done
		labels=("${cutl[@]}")
		echo "$OK_TAG only ${#labels[@]} row(s): ${labels[*]}"
	fi
	# the record directory: outside any checkout, or ignored by it (records/)
	p=$out
	while [ ! -d "$p" ]; do p=$(dirname "$p"); done
	if [ "$(git -C "$p" rev-parse --is-inside-work-tree 2>/dev/null)" = true ] &&
		! git -C "$p" check-ignore -q -- "$(realpath -m "$out")" 2>/dev/null; then
		rdie "$out is inside a git checkout and not ignored by it: the record holds the board's console, which is never committed; use records/ok3572-c (the default) or a directory outside it"
	fi
	# which image runs (<img-dir>/*/zephyr/.config): the record the slice reads
	local nir
	nir=$(ok_nir_of "$img")
	[ "$nir" != mixed ] || rdie "the images of $img are of both kinds (CONFIG_YAKOGL_MALI_SHADER_NIR=y and not): the images of one directory are all of one kind"
	if [ -f "$out/image-variant.txt" ] && [ "$(grep -v '^#' "$out/image-variant.txt")" != "$(ok_variant_lines "$nir")" ]; then
		rdie "$out/image-variant.txt records $(grep '^variant=' "$out/image-variant.txt"), the images of $img are $(ok_variant_lines "$nir" | head -1): runs of two kinds of image never share a record directory; use a fresh <out-dir>"
	fi
	echo "$OK_TAG image: CONFIG_YAKOGL_MALI_SHADER_NIR=$nir ($out/image-variant.txt)"
	# the EGL config of the images, likewise
	local ms4
	ms4=$(ok_ms4_of "$img")
	[ "$ms4" != mixed ] || rdie "the images of $img are of both kinds (the multisample config and not): the images of one directory are all of one kind"
	if [ "$ms4" != unknown ] && [ -f "$out/image-gl-config.txt" ] && [ "$(grep -v '^#' "$out/image-gl-config.txt")" != "$(ok_gl_config_line "$ms4")" ]; then
		rdie "$out/image-gl-config.txt records $(grep -v '^#' "$out/image-gl-config.txt"), the images of $img are $(ok_gl_config_line "$ms4"): runs of two kinds of image never share a record directory; use a fresh <out-dir>"
	fi
	[ "$ms4" != y ] || echo "$OK_TAG image: $(ok_gl_config_line y) ($out/image-gl-config.txt)"
	# the board
	if [ -z "${BOARD_HOST:-}" ] && [ -n "${RESOURCE_OK3572_C_SSH:-}" ]; then
		export BOARD_HOST=$RESOURCE_OK3572_C_SSH
		echo "$OK_TAG board: RESOURCE_OK3572_C_SSH (the lease; value not shown)"
	fi
	[ -n "${BOARD_HOST:-}" ] || rdie "no board: set BOARD_HOST, or lease resource:ok3572-c (RESOURCE_OK3572_C_SSH)"
	# the console
	local filemode=0
	case "${BOARD_UART:-}" in
	'') rdie "no console: set BOARD_UART (host:port of the console's bridge, a local device, or file:<path> when the farm's serial server holds the bridge)" ;;
	file:?*) filemode=1; echo "$OK_TAG console: BOARD_UART=file:... (the farm's serial server holds the bridge: the session agent stops the autoboot and types each row's typed-lines.txt; value not shown)" ;;
	*) echo "$OK_TAG console: BOARD_UART (the helper types the route itself; value not shown)" ;;
	esac
	if [ "$dry" = 0 ]; then
		mkdir -p "$out" || rdie "cannot create $out"
		{
			echo "# ok3572-deqp-images.sh --run: the image that ran, from $img/*/zephyr/.config"
			ok_variant_lines "$nir"
		} > "$out/image-variant.txt" || rdie "cannot write $out/image-variant.txt"
		if [ "$ms4" != unknown ]; then
			{
				echo "# ok3572-deqp-images.sh --run: the EGL config of the image that ran, from $img/*/zephyr/.config"
				ok_gl_config_line "$ms4"
			} > "$out/image-gl-config.txt" || rdie "cannot write $out/image-gl-config.txt"
		fi
		# the table that was read: the slice writer names it in its scope line
		local tabrel
		tabrel=$(realpath -m -- "$table")
		tabrel=${tabrel#"$repo"/}
		# a table outside tools/cts (a scratch copy) leaves no file: the writer's default
		case $tabrel in
		tools/cts/*.txt) echo "$tabrel" > "$out/rows-file.txt" || rdie "cannot write $out/rows-file.txt" ;;
		esac
	fi
	local bsh=${OK3572_BOARD_SH:-$repo/tools/board.sh}
	local cf=
	[ "$chain" = 0 ] || cf=" --chain${batch:+ --batch $batch}"
	local resume="$0 --run$cf${rowsf:+ --rows $rowsf}${lostof:+ --rerun-lost-of $lostof} $table $img $out"
	if [ "$chain" = 1 ]; then
		ok_chain "$dry" "$bsh" "$table" "$img" "$out" "$filemode" "$resume" "${labels[@]}"
		return $?
	fi
	if [ "$dry" = 1 ]; then
		for lab in "${labels[@]}"; do
			im=$img/$lab/zephyr/zephyr.bin
			if [ ! -s "$im" ]; then echo "$OK_TAG dry run: $lab: no image $im (not built): left"; continue; fi
			st=$(ok_row_state "$out" "$lab" "$im")
			case "$st" in
			done | incomplete*) echo "$OK_TAG dry run: $lab: has its record (${st%% *}): skipped"; continue ;;
			esac
			echo "$OK_TAG dry run: $lab: bash $bsh --dry-run ok3572-c run $im $out $lab"
			bash "$bsh" --dry-run ok3572-c run "$im" "$out" "$lab" || return $?
		done
		return 0
	fi
	mkdir -p "$out" || rdie "cannot create $out"
	log=$out/run-$(date +%Y%m%d-%H%M%S).log
	: > "$log" || rdie "cannot write $log"
	# tree.txt: the rows of this tree, one "<label>\t<image>" line each
	for lab in "${labels[@]}"; do printf '%s\t%s\n' "$lab" "$img/$lab/zephyr/zephyr.bin"; done > "$out/tree.txt"
	echo "$OK_TAG tree of $table (${#labels[@]} rows), images $img, record $out (board.sh's lines also in $log)"
	n=0
	for lab in "${labels[@]}"; do
		n=$((n + 1))
		im=$img/$lab/zephyr/zephyr.bin
		if [ ! -s "$im" ]; then echo "$OK_TAG $lab: no image $im (not built): left"; continue; fi
		st=$(ok_row_state "$out" "$lab" "$im")
		case "$st" in
		done | incomplete*) echo "$OK_TAG $lab: has its record (${st%% *}): skipped"; continue ;;
		esac
		echo "=== $lab ($n of ${#labels[@]}) $(date '+%F %T')" | tee -a "$log"
		[ "$filemode" = 0 ] || echo "$OK_TAG $lab: file mode: type the lines of $out/<the new run directory of $lab>/typed-lines.txt when board.sh names them"
		rc=0
		bash "$bsh" ok3572-c run "$im" "$out" "$lab" < /dev/null 2>&1 | tee -a "$log"
		rc=${PIPESTATUS[0]}
		echo "=== $lab rc=$rc $(date '+%F %T')" | tee -a "$log"
		rd=$(ok_row_dir "$out" "$lab") && ok_row_classify "$rd" "$lab"
		case "$rc" in 0 | 4) rc=0 ;; *) break ;; esac
	done
	ok_console_rows "$out"
	ok_stop_report "$rc" "$out" "$log" "$resume"
}

# ok_chain DRY BOARD_SH TABLE IMG OUT FILEMODE RESUME LABEL...: --run --chain.
# The rows left (built, no record) go to board.sh's ok3572-c chain, --batch
# at a time; a chain that ended with rows left (rc 0 or 4) is followed by the
# next from the first row without a record; any other rc stops the tree.
ok_chain() {
	local dry=$1 bsh=$2 table=$3 img=$4 out=$5 filemode=$6 resume=$7 lab im st rc=0 todo=() args=() log n before after last
	shift 7
	local labels=("$@") tag=$OK_TAG
	[ "$dry" = 0 ] || tag="$OK_TAG dry run:"
	# ok_chain_todo: todo = the rows left now, built, at most --batch of them
	ok_chain_todo() {
		todo=()
		for lab in "${labels[@]}"; do
			im=$img/$lab/zephyr/zephyr.bin
			[ -s "$im" ] || continue
			st=$(ok_row_state "$out" "$lab" "$im")
			[ "$st" = left ] || continue
			todo+=("$lab")
			[ -z "$batch" ] || [ ${#todo[@]} -lt "$batch" ] || break
		done
	}
	for lab in "${labels[@]}"; do
		im=$img/$lab/zephyr/zephyr.bin
		if [ ! -s "$im" ]; then echo "$tag $lab: no image $im (not built): left"; continue; fi
		st=$(ok_row_state "$out" "$lab" "$im")
		case "$st" in
		done | incomplete*) echo "$tag $lab: has its record (${st%% *}): skipped" ;;
		esac
	done
	if [ "$dry" = 1 ]; then
		# the chains as they would start; no row has a record after a dry run,
		# so each next batch is the next rows of the table
		local nb=$batch i=0
		batch=
		ok_chain_todo
		local all=("${todo[@]}")
		batch=${nb:-${#all[@]}}
		[ ${#all[@]} != 0 ] || { echo "$OK_TAG dry run: no row left to chain"; return 0; }
		while [ "$i" -lt ${#all[@]} ]; do
			args=()
			for lab in "${all[@]:i:batch}"; do args+=("$img/$lab/zephyr/zephyr.bin" "$lab"); done
			echo "$OK_TAG dry run: chain of ${all[*]:i:batch}: bash $bsh --dry-run ok3572-c chain $out <image> <label>..."
			bash "$bsh" --dry-run ok3572-c chain "$out" "${args[@]}" || return $?
			i=$((i + batch))
		done
		return 0
	fi
	mkdir -p "$out" || { echo "$OK_TAG cannot create $out" >&2; return 2; }
	log=$out/run-$(date +%Y%m%d-%H%M%S).log
	: > "$log" || { echo "$OK_TAG cannot write $log" >&2; return 2; }
	for lab in "${labels[@]}"; do printf '%s\t%s\n' "$lab" "$img/$lab/zephyr/zephyr.bin"; done > "$out/tree.txt"
	echo "$OK_TAG tree of $table (${#labels[@]} rows), images $img, record $out, chained at U-Boot's prompt${batch:+ $batch rows at a time} (board.sh's lines also in $log)"
	while :; do
		ok_chain_todo
		[ ${#todo[@]} != 0 ] || break
		args=()
		for lab in "${todo[@]}"; do args+=("$img/$lab/zephyr/zephyr.bin" "$lab"); done
		before=$(ok_chain_count)
		echo "=== chain ${todo[*]} $(date '+%F %T')" | tee -a "$log"
		[ "$filemode" = 0 ] || echo "$OK_TAG chain: file mode: type each row's typed-lines.txt in its run directory as board.sh names it, one row after the other"
		bash "$bsh" ok3572-c chain "$out" "${args[@]}" < /dev/null 2>&1 | tee -a "$log"
		rc=${PIPESTATUS[0]}
		# the row the chain stopped at: the last of it with a run directory
		last=${todo[0]}
		for lab in "${todo[@]}"; do
			rd=$(ok_row_dir "$out" "$lab") || continue
			ok_row_classify "$rd" "$lab"
			last=$lab
		done
		echo "=== $last rc=$rc $(date '+%F %T')" | tee -a "$log"
		case "$rc" in 0 | 4) rc=0 ;; *) break ;; esac
		after=$(ok_chain_count)
		# a chain that recorded no row would be made again as it was: stop
		if [ "$after" = "$before" ]; then
			echo "$OK_TAG chain of ${todo[*]} recorded no row: stopped (see $log)"
			rc=4
			break
		fi
	done
	ok_console_rows "$out"
	ok_stop_report "$rc" "$out" "$log" "$resume"
}

# ok_chain_count: the rows of OUT/tree.txt with a record (done or incomplete)
ok_chain_count() {
	local lab im c=0
	while IFS=$'\t' read -r lab im; do
		[ "$(ok_row_state "$out" "$lab" "$im")" = left ] || c=$((c + 1))
	done < "$out/tree.txt"
	echo "$c"
}

# ok_row_dir OUT LABEL: the newest run directory of LABEL in OUT, if any
ok_row_dir() {
	local d
	while IFS= read -r d; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-[0-9a-f]{8}(\..*)?$ ]] && [ "${BASH_REMATCH[1]}" = "$2" ] && { echo "$d"; return 0; }
	done < <(ls -1dt "$1"/*/ 2>/dev/null)
	return 1
}

# ok_row_classify RUNDIR LABEL: RUNDIR/console-row.txt
ok_row_classify() {
	local rd=$1 lab=$2 back= c tmp img=
	grep -qx 'back=1' "$rd/meta.txt" 2>/dev/null && [ "$(sed -n 's/^rc_cycle=//p' "$rd/meta.txt" | tail -1)" != 5 ] && back=--back
	tmp=$(mktemp "$rd/.console-row.XXXXXX") || return 1
	python3 -I "$HERE/ok3572_tree_row.py" --header > "$tmp"
	c=
	[ -s "$rd/image-console.txt" ] && img=$rd/image-console.txt
	[ -f "$rd/console.txt" ] && c=$rd/console.txt
	[ -z "$c" ] && [ -f "$rd/console.raw" ] && c=$rd/console.raw
	# pstore mode (OK3572_IMAGE_CONSOLE=pstore): the image's console is image-console.txt
	[ -z "$c" ] && [ -s "$rd/image-console.txt" ] && { c=$rd/image-console.txt; img=; }
	if [ -n "$c" ]; then
		python3 -I "$HERE/ok3572_tree_row.py" --label "$lab" ${back:+$back} ${img:+--image "$img"} "$c" >> "$tmp"
	elif [ -n "$back" ]; then
		printf '%s\tconsole-lost\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	else
		printf '%s\tnoboot\t-\t-\tno console captured\n' "$lab" >> "$tmp"
	fi
	mv "$tmp" "$rd/console-row.txt"
}

# ok_row_state OUT LABEL IMAGE: done | incomplete <dir> | left
case "${DEQP_MS4:-0}" in
0 | 1) ;;
*) echo "ok3572-deqp-images: DEQP_MS4='$DEQP_MS4': 1 (the multisample image, ms4.conf) or 0/unset (the default images)" >&2; exit 2 ;;
esac
ok_row_state() {
	local out=$1 lab=$2 im=$3 sha8='[0-9a-f]{8}' d st=left
	[ -f "$im" ] && sha8=$(sha256sum "$im" | cut -c1-8)
	for d in "$out"/*/; do
		d=${d%/}
		[[ ${d##*/} =~ ^[0-9]{8}-[0-9]{4}-(.+)-($sha8)$ ]] && [ "${BASH_REMATCH[1]}" = "$lab" ] || continue
		[ -f "$d/INDEX.txt" ] || continue
		if [ "$(sed -n 's/^rc_cycle=//p' "$d/meta.txt" 2>/dev/null | tail -1)" = 5 ]; then
			st="incomplete $d"
		else
			echo done
			return
		fi
	done
	echo "$st"
}

# ok_console_rows OUT: OUT/console-rows.tsv and the one-line count
ok_console_rows() {
	local out=$1 lab _i rd n=0 m=0 nd=0 nr=0 nh=0 nb=0 nl=0 nc=0 st
	[ -f "$out/tree.txt" ] || return 0
	python3 -I "$HERE/ok3572_tree_row.py" --header > "$out/console-rows.tsv"
	while IFS=$'\t' read -r lab _i; do
		m=$((m + 1))
		if ! rd=$(ok_row_dir "$out" "$lab"); then nl=$((nl + 1)); continue; fi
		[ -f "$rd/console-row.txt" ] || ok_row_classify "$rd" "$lab"
		sed -n 2p "$rd/console-row.txt" >> "$out/console-rows.tsv"
		st=$(sed -n 2p "$rd/console-row.txt" | cut -f2)
		n=$((n + 1))
		case "$st" in
		done) nd=$((nd + 1)) ;;
		reset) nr=$((nr + 1)) ;;
		noboot) nb=$((nb + 1)) ;;
		console-lost) nc=$((nc + 1)) ;;
		*) nh=$((nh + 1)) ;;
		esac
	done < "$out/tree.txt"
	echo "$OK_TAG console: $n of $m rows: done $nd, reset $nr, hang $nh, console-lost $nc, noboot $nb, not run $nl ($out/console-rows.tsv)"
}

# ok_stop_report RC OUT LOG RESUME: INCOMPLETE.txt and the stop's lines
ok_stop_report() {
	local rc=$1 out=$2 log=$3 resume=$4 lab im st left=() inc=() last why
	while IFS=$'\t' read -r lab im; do
		st=$(ok_row_state "$out" "$lab" "$im")
		case "$st" in
		done) ;;
		incomplete*) inc+=("$lab ${st#incomplete }") ;;
		*) left+=("$lab") ;;
		esac
	done < "$out/tree.txt"
	if [ "$rc" = 0 ] && [ ${#inc[@]} = 0 ] && [ ${#left[@]} = 0 ]; then
		rm -f "$out/INCOMPLETE.txt"
		echo "$OK_TAG the tree is complete: every row of $out/tree.txt has its record"
		return 0
	fi
	last=$(grep -aoE '^=== [A-Za-z0-9_-]+ rc=[0-9]+ ' "$log" | tail -1 | awk '{print $2, $3}')
	case "$rc" in
	0) why="the tree ended, with rows left (no image) or recorded incomplete" ;;
	5) why="NEEDS-PERSON: Linux did not come back from a new boot after the row (board.sh rc 5); nothing more was sent to the board; it needs its power switched (a person at the carrier's switch, or the farm's power unit for the board) and ssh answering before resuming" ;;
	3) why="a row was refused before its reboot (nothing staged or changed on the board for it): the console busy (its bridge takes one client) or the board not answering; see the row's lines in $log" ;;
	2) why="board.sh refused the row (rc 2: usage, the image, or a leftover stage on /userdata; with --chain also /userdata's free space short of the chain's images: a smaller --batch); see $log" ;;
	*) why="board.sh ended with rc $rc (see $log)" ;;
	esac
	{
		echo "ok3572-deqp-images --run: INCOMPLETE $(date '+%F %T')"
		echo "stopped: rc $rc${last:+ at ${last% *} (${last#* })}: $why"
		echo "incomplete (run, the board not back: recorded, skipped by a resume; move the directory out of $out to run the row again): ${#inc[@]}"
		for st in ${inc[@]+"${inc[@]}"}; do echo "  ${st%% *} ${st#* }"; done
		echo "left (no finished run): ${#left[@]}${left[*]:+: ${left[*]}}"
		echo "resume: $resume"
		echo "  (the same environment by name: BOARD_HOST or the lease, BOARD_UART)"
	} > "$out/INCOMPLETE.txt"
	sed "s/^/$OK_TAG /" "$out/INCOMPLETE.txt"
	# every row was tried and none stopped the tree, but some are not
	# finished (no image, or recorded incomplete): not a whole tree
	[ "$rc" != 0 ] || return 1
	return "$rc"
}

# ---- the build: one base image per tree and kind, a slot payload per row ----
# (the T6 mechanism of tools/cts/t6-deqp-images.sh, reused, not shared: its
# build verb stays its own)
OK_SLOTCONF=$HERE/../../driver/samples/zephyr/deqp/boards/ok3572_c.conf
ok_die() { echo "ok3572-deqp-images: $*" >&2; exit 2; }
# ok_rows TABLE OUT [LABEL...]: "<LABEL> <filter>" per selected row, through
# the builder's own --dry-run. A LABEL that is not a row, a row with cmake
# arguments of its own (a "(with ...)" marker: one image serves every row),
# the label base or no row at all: exit 2.
ok_rows() {
	local table=$1 out=$2 rows l bad
	shift 2
	# without the image-wide switches: their cmake arguments are the image's,
	# not a row's own
	rows=$(env -u DEQP_MODULE -u MALI_SHADER_NIR "$BUILDER" ok3572_c --dry-run "$table" "$out" "$@") ||
		ok_die "the rows of $table did not resolve (the builder's message is above)"
	for l in "$@"; do
		grep -qxF -- "$l" <<<"$(cut -d' ' -f1 <<<"$rows")" || ok_die "unknown row $l in $table"
	done
	[ -n "$rows" ] || ok_die "no rows selected in $table"
	bad=$(grep -m1 ' \[.*\]$' <<<"$rows")
	[ -z "$bad" ] || ok_die "row ${bad%% *} has cmake arguments of its own (${bad##* [}: one image serves every row of the tree, its case list is the only thing a row changes"
	grep -q '^base ' <<<"$rows" && ok_die "a row of $table is labelled base, the name of the image every row is written from"
	printf '%s\n' "$rows"
}
# the slot's room, from the board's conf (Kconfig DEQP_CASE_SLOT_SIZE, the NUL
# included); a row's filter must be shorter
ok_slot_size() { sed -n 's/^CONFIG_DEQP_CASE_SLOT_SIZE=\([0-9][0-9]*\)$/\1/p' "$OK_SLOTCONF" | tail -1; }
# ok_fits ROWS: exit 2 naming the first row whose filter does not fit the slot;
# a filter is never cut
ok_fits() {
	local size l f
	grep -qx 'CONFIG_DEQP_CASE_SLOT=y' "$OK_SLOTCONF" || ok_die "$OK_SLOTCONF does not set CONFIG_DEQP_CASE_SLOT=y: the image would carry no slot"
	size=$(ok_slot_size)
	[ -n "$size" ] || ok_die "$OK_SLOTCONF does not set CONFIG_DEQP_CASE_SLOT_SIZE"
	while IFS= read -r l; do
		f=${l#* }
		[ "${#f}" -lt "$size" ] || ok_die "row ${l%% *}: its filter is ${#f} bytes, the slot holds $((size - 1)) (CONFIG_DEQP_CASE_SLOT_SIZE in $OK_SLOTCONF): nothing built"
	done <<<"$1"
}
# the filter the image runs when its slot is not written
ok_base_filter() { [ "${DEQP_MODULE:-gles2}" = gles3 ] && echo 'dEQP-GLES3.info.*' || echo 'dEQP-GLES2.info.*'; }
# ok_base_table FILE: the one-row table of the base image
ok_base_table() {
	local mark=
	[ "${DEQP_MS4:-0}" != 1 ] || mark=' (with ms4.conf)'
	printf '# image base: the one image of the tree; each row writes its case list into a copy'"'"'s slot%s\n%s\n' "$mark" "$(ok_base_filter)" > "$1"
}

# ok_build ARGS: [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
ok_build() {
	local have_ms4 a pos=() dry=0 keep=0 img table want have rows head bt brc bsha bbuild bline bs l f rc sha line stop= failed=() n=0 size long
	for a in "$@"; do
		case "$a" in
		--dry-run) dry=1 ;;
		--keep-going) keep=1 ;;
		-*) ok_die "unknown option $a" ;;
		*) pos+=("$a") ;;
		esac
	done
	[ ${#pos[@]} -ge 2 ] || ok_die "usage: $0 [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]"
	table=${pos[0]} img=${pos[1]}
	want=$(ok_nir_want)
	have=$(ok_nir_of "$img")
	case "$have" in
	unknown | "$want") ;;
	*) ok_die "the images of $img have CONFIG_YAKOGL_MALI_SHADER_NIR=$have, MALI_SHADER_NIR asks for $want: use a fresh directory, the images of one directory are all of one kind" ;;
	esac
	# the base of another config (multisample or not) is not reused
	if [ -f "$img/base/zephyr/.config" ]; then
		have_ms4=n
		grep -qx 'CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"' "$img/base/zephyr/.config" && have_ms4=y
		[ "$have_ms4" = "$([ "${DEQP_MS4:-0}" = 1 ] && echo y || echo n)" ] ||
			ok_die "the base image of $img has the multisample config: $have_ms4, DEQP_MS4 asks for the other: use a fresh directory, the images of one directory are all of one kind"
	fi
	# images of two commits never mix
	head=$(git -C "$HERE/../.." rev-parse -q --verify HEAD 2>/dev/null)
	if [ -n "$head" ] && [ -s "$img/COMMIT" ] && [ "$(head -n1 "$img/COMMIT")" != "$head" ]; then
		ok_die "$img/COMMIT is $(head -n1 "$img/COMMIT" | cut -c1-8), this checkout is ${head:0:8}: use a fresh directory, images of two commits must not mix"
	fi
	rows=$(ok_rows "$table" "$img" "${pos[@]:2}") || exit 2
	ok_fits "$rows"
	bt=$(mktemp "${TMPDIR:-/tmp}/ok3572base.XXXXXX") || ok_die "cannot make a temporary table"
	ok_base_table "$bt"
	if [ "$dry" = 1 ]; then
		size=$(ok_slot_size)
		long=$(while read -r _ f; do echo "${#f}"; done <<<"$rows" | sort -n | tail -1)
		echo "ok3572-deqp-images: --dry-run: nothing is built. One base image for the tree, each row a copy of it whose case slot holds the row's filter (slot room $((size - 1)) bytes, CONFIG_DEQP_CASE_SLOT_SIZE in boards/ok3572_c.conf; the longest selected filter is $long bytes)"
		read -r _ brc bsha _ 2>/dev/null < "$img/base.built"
		if [ "${brc:-}" = rc=0 ] && [ -s "$img/base/zephyr/zephyr.bin" ] && [ "${bsha#sha256=}" = "$(sha256sum "$img/base/zephyr/zephyr.bin" | cut -d' ' -f1)" ]; then
			echo "base: built in $img/base (base.built rc=0, sha256 ${bsha:7:8}): reused, no build"
		else
			"$BUILDER" ok3572_c --dry-run "$bt" "$img" || { rm -f "$bt"; return 2; }
			echo "  build: $BUILDER ok3572_c <the base row> $img: cmake -GNinja -B $img/base -DBOARD=ok3572_c, ninja (the tree's only image build)"
			[ "${DEQP_MS4:-0}" != 1 ] || echo "  the multisample image (DEQP_MS4=1): ms4.conf, its .config must say CONFIG_DEQP_GL_CONFIG_NAME=\"rgba8888d24s8ms4\""
			[ "$want" = y ] || echo "  the old walks' image (MALI_SHADER_NIR=0): old-walks.conf, its .config must not say CONFIG_YAKOGL_MALI_SHADER_NIR=y; --run records variant=oldwalks"
		fi
		rm -f "$bt"
		while IFS= read -r line; do
			l=${line%% *} f=${line#* }
			echo "$line"
			echo "  slot: python3 -I $HERE/mp2-deqp-slot.py write $img/base/zephyr/zephyr.bin --filter <the filter, ${#f} bytes> -o $img/$l/zephyr/zephyr.bin"
		done <<<"$rows"
		return 0
	fi
	# the base image: built once per tree and kind. One already built into this
	# directory (base.built rc=0, the image's sha256 as recorded; COMMIT is this
	# checkout's, checked above) is reused, so a later selective call only
	# writes its rows' slots.
	local base=$img/base/zephyr/zephyr.bin
	read -r _ brc bsha bbuild _ 2>/dev/null < "$img/base.built"
	if [ "${brc:-}" = rc=0 ] && [ -s "$base" ] && [ "${bsha#sha256=}" = "$(sha256sum "$base" | cut -d' ' -f1)" ]; then
		echo "ok3572-deqp-images: the base image of this commit is built: $base (${bsha:7:8}), reused"
		brc=0
		rm -f "$bt"
	else
		"$BUILDER" ok3572_c "$bt" "$img"
		brc=$?
		rm -f "$bt"
		# 0 built, 1 not built (the builder named it, base.built written);
		# any other code: refused before building, the code stands
		case $brc in 0 | 1) ;; *) return $brc ;; esac
		# no base.built: the builder stopped before the image (an unset
		# ZEPHYR_WS or DEQP_WORK ends it with 1): refused, no row is written
		if [ ! -f "$img/base.built" ]; then
			echo "ok3572-deqp-images: the builder ended (rc $brc) without $img/base.built: refused before the image (its message is above), no row written" >&2
			return 2
		fi
		read -r _ _ bsha bbuild _ 2>/dev/null < "$img/base.built"
		if [ "$brc" = 0 ]; then
			bline=$(cat "$img/base.built")
			# the switch reached the image's Kconfig, or it is not the one asked for
			have=n
			grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$img/base/zephyr/.config" 2>/dev/null && have=y
			if [ "$have" != "$want" ]; then
				echo "ok3572-deqp-images: $img/base/zephyr/.config has CONFIG_YAKOGL_MALI_SHADER_NIR=$have, MALI_SHADER_NIR asked for $want: the image is not the one asked for, counted as not built" | tee -a "$img/base.log" >&2
				printf '%s\n' "${bline/ rc=0 / rc=wrong_nir }" > "$img/base.built"
				brc=1
			elif have_ms4=n; grep -qx 'CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4"' "$img/base/zephyr/.config" 2>/dev/null && have_ms4=y
				[ "$have_ms4" != "$([ "${DEQP_MS4:-0}" = 1 ] && echo y || echo n)" ]; then
				echo "ok3572-deqp-images: $img/base/zephyr/.config has the multisample config: $have_ms4, DEQP_MS4 asked for the other: the image is not the one asked for, counted as not built" | tee -a "$img/base.log" >&2
				printf '%s\n' "${bline/ rc=0 / rc=wrong_ms4 }" > "$img/base.built"
				brc=1
			elif [ -n "$head" ]; then
				# the build string is the commit's (git describe at cmake time),
				# or the image is not this checkout's
				bs=${bbuild#build=}
				bs=${bs%-dirty}
				if [ "$(git -C "$HERE/../.." rev-parse -q --verify "$bs^{commit}" 2>/dev/null)" != "$head" ]; then
					echo "ok3572-deqp-images: $img/base.built says $bbuild, not this checkout's commit ${head:0:8}: the image is not the one asked for, counted as not built" | tee -a "$img/base.log" >&2
					printf '%s\n' "${bline/ rc=0 / rc=wrong_build }" > "$img/base.built"
					brc=1
				fi
			else
				echo "ok3572-deqp-images: $(cd "$HERE/../.." && pwd) has no git HEAD: the base image's build string ($bbuild) is not checked against a commit" >&2
			fi
			[ "$brc" != 0 ] || [ "$want" = y ] || echo "ok3572-deqp-images: the image has CONFIG_YAKOGL_MALI_SHADER_NIR=n (MALI_SHADER_NIR=0, old-walks.conf)"
		fi
	fi
	# one slot payload per row: a copy of the base image whose case slot holds
	# the row's filter (tools/cts/mp2-deqp-slot.py writes and reads it back), at
	# <LABEL>/zephyr/zephyr.bin where --run and board.sh take a row's image;
	# <LABEL>/build.ninja and <LABEL>/zephyr/.config are links to base's
	# (board.sh reads the build ids beside an image, --run the image's kind)
	[ "$brc" = 0 ] || stop=base
	while read -r l f; do
		n=$((n + 1))
		sha=none
		if [ "$stop" = base ]; then
			rc=no_base
		elif [ -n "$stop" ]; then
			rc=stopped
		elif [ -e "$img/$l" ]; then
			echo "$l: $img/$l exists, not reused" >&2
			rc=exists
		else
			mkdir -p "$img/$l/zephyr" && ln -s ../base/build.ninja "$img/$l/build.ninja" &&
				ln -s ../../base/zephyr/.config "$img/$l/zephyr/.config" &&
				python3 -I "$HERE/mp2-deqp-slot.py" write "$base" --filter "$f" -o "$img/$l/zephyr/zephyr.bin" > "$img/$l.log" 2>&1
			rc=$?
			[ "$rc" = 0 ] || rc=slot
			[ "$rc" != 0 ] || [ -s "$img/$l/zephyr/zephyr.bin" ] || rc=no_image
			[ "$rc" != 0 ] || sha=$(sha256sum "$img/$l/zephyr/zephyr.bin" | cut -d' ' -f1)
		fi
		line="$l rc=$rc sha256=$sha ${bbuild:-build=none}"
		printf '%s\n' "$line" > "$img/$l.built" || { rc=no_record; echo "ok3572-deqp-images: cannot write $img/$l.built" >&2; }
		echo "$line"
		case $rc in
		0) ;;
		no_base | stopped) failed+=("$l rc=$rc (not tried)") ;;
		slot) failed+=("$l rc=slot log $img/$l.log"); [ "$keep" = 1 ] || stop=${stop:-$l} ;;
		*) failed+=("$l rc=$rc"); [ "$keep" = 1 ] || stop=${stop:-$l} ;;
		esac
	done <<<"$rows"
	if [ ${#failed[@]} != 0 ]; then
		{
			echo "ok3572-deqp-images: ${#failed[@]} of $n row image(s) not written:"
			printf '  %s\n' "${failed[@]}"
			case $stop in
			base) echo "ok3572-deqp-images: the base image was not built ($(cat "$img/base.built" 2>/dev/null), log $img/base.log): no row has a slot payload" ;;
			?*) echo "ok3572-deqp-images: stopped at $stop (--keep-going writes the rows after a failed one)" ;;
			esac
		} >&2
		brc=1
	fi
	[ -z "$head" ] || [ ! -d "$img" ] || echo "$head" > "$img/COMMIT"
	return $brc
}

case "${1:-}" in
--help | -h)
	sed -n '/^# Stage 2 of dEQP/,/^HERE=/p' "$0" | sed '$d; s/^# \{0,1\}//'
	sed -n '/^# ---- --run:/,/^OK_TAG=/p' "$0" | sed '1d; $d; s/^# \{0,1\}//'
	exit 0
	;;
--run)
	shift
	ok_run "$@"
	exit $?
	;;
--merge)
	shift
	[ $# -ge 2 ] || { echo "usage: $0 --merge <out.tsv> <earlier-records-dir> [<rerun-dir>...]" >&2; exit 2; }
	exec python3 -I "$HERE/ok3572_tree_row.py" --merge "$@"
	;;
esac
ok_build "$@"
exit $?
