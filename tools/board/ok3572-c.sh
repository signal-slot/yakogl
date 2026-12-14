# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/ok3572-c.sh - the Forlinx OK3572-C (RK3572, Mali-G310), for
# tools/board.sh: its facts (hook_ok3572_c_facts) and its own steps and
# functions. SOURCE it: board.sh sources every tools/board/*.sh after the
# arguments; at the top level it only defines functions and sets its own
# variables.
#
# ok3572-c is the Forlinx OK3572-C (RK3572, Mali-G310) under Forlinx's
# Buildroot image: uboot-mmc only, the typed one-shot at U-Boot's "=> "
# prompt through tools/ok3572_uboot_console.py (run_ok3572_typed, below),
# with BOARD_UART required (host:port of the console's bridge, or a device).
# Linux stages the image under /userdata/yakogl (the eMMC's partition 8,
# ext4, U-Boot's mmc 0:8: the one place the owner allows a write), read back
# by sha256, and reboots; the helper stops the autoboot with the space key,
# leaves Forlinx's menu with "0", and types "ext4load", "md5sum" and, when
# U-Boot's md5 of the loaded bytes is the host's, "go 0x60000000" (the
# image's zephyr,sram); else "reset". Nothing is stored in U-Boot's
# environment and no other partition is written. The board's own supply has
# only the switch on the carrier, and U-Boot's prompt has no watchdog: every
# path of the helper that reached the prompt ends in "go" or "reset", the
# image arms WDT0 at boot, and a run whose Linux does not come back says
# NEEDS-PERSON and is rc 5 (recovery is a power cycle through the farm's
# power unit ok3572-c-kvm-power by the session holding it, or the carrier's
# switch; the owner's limits are unchanged: only /userdata written, no
# saveenv, every path ends in go or reset). The verdict is the helper's scan
# of the console; OK3572_EXPECT=watchdog turns it round for an image that
# must end by WDT0's reset (ok3572_hello's wdt_proof.conf). run, probe (the
# cycle with no file staged: the load fails, "reset" is typed), reads and
# status; every other verb is refused. reads <logdir> is B1 of
# docs/notes/ok3572-c-board-reads.md, U-Boot's prompt read and nothing
# else: no file staged and nothing written on the board but the lease (in
# the tmpfs), the reboot, and the helper's "reads" mode types its fixed
# read-only commands (version, coninfo, help, bdinfo, printenv, mmc list,
# mmc part; the caller gives none, every other line is refused) and saves
# each answer into the run directory (uboot-read-<n>-<command>.txt,
# uboot-reads.txt), then "reset" on every path; verdict reads_ok when every
# read was answered, reset typed and Linux back. BOARD_UART=file:<path>
# when the farm's serial server holds the bridge (a leased console): the
# helper only follows the
# file, and the session agent stops the autoboot and types
# <rundir>/typed-lines.txt through the server, then appends the console to
# the file (docs/notes/ok3572-c-uboot-route.md, "When the farm's serial
# server holds the bridge"); for reads the answers are then cut from the
# console by the helper's reads-split. With OK3572_IMAGE_CONSOLE=pstore the
# image's console is read over ssh after the cycle from the board's Linux
# (/sys/fs/pstore/console-ramoops-0, where the image copies it), and the
# file needs only U-Boot's part up to the go (run_ok3572_typed).
# chain <logdir> <image> <label>... is the rows of a tree chained at U-Boot's
# prompt (tools/cts/ok3572-deqp-images.sh --run --chain): every image staged
# under /userdata/yakogl and read back in one Linux session (refused, rc 2,
# when /userdata's free space does not hold them all), one reboot, and each
# image's PSCI reset brings U-Boot back for the next row's one-shot (the same
# four lines, typed by a new helper as the row's end line shows; in the file
# mode the session agent types each row's typed-lines.txt); after the last
# row, or a row that did not end by its end line, nothing is typed, U-Boot
# boots Linux and every staged file is removed. Each row keeps run's own run
# directory and verdict line; "ok3572-c chain" above cmd_chain has the rest.

# hook_ok3572_c_facts: what differs on this board from board.sh's defaults
hook_ok3572_c_facts() {
    # The Forlinx OK3572-C (docs/notes/pre-study-ok3572-c.md): the typed
    # one-shot at U-Boot's prompt (run_ok3572_typed,
    # tools/ok3572_uboot_console.py).
    BOOTS="uboot-mmc"
    # /userdata is the eMMC's partition 8 (ext4), U-Boot's mmc 0:8
    NB_MMC=0:8; MMC_PART=/dev/mmcblk0p8
    # driver/boards/forlinx/ok3572_c/ok3572_c.dts zephyr,sram: 256 MiB at
    # 0x60000000, the link, load and go address
    YAKO_ADDR=0x60000000; LOAD_END=0x70000000
    # driver/zephyr/lib/board/ok3572_c/ok3572_c.c, s_marker
    MARKER='yakogl-wdt: ok3572_c WDT0 armed at boot'
    NB_WATCHDOG=WDT0
    # root logs in over ssh and the image has no sudo
    SU=
    NO_CONSOLE_WHY="BOARD_UART was not set"
    # the board glue's line that ends every image (ok3572_c_reset)
    END_RE_DEFAULT='^ok3572_c: [^:]+: PSCI SYSTEM_RESET at '
    LEGACY_RE=
    TREE_RETRIES_DEFAULT=0
}

# ok3572-c: the typed route stores nothing and stages on /userdata only
# hook_ok3572_c_verbs: the verbs of the typed route, and OK3572_EXPECT
hook_ok3572_c_verbs() {
    case "$VERB" in
    run | probe | reads | status | tally | diff | chain) ;;
    *)
        echo "board.sh ok3572-c: '$VERB' is refused: the board's route is the typed one-shot (run, probe, status; chain, the rows of a tree chained at U-Boot's prompt) and U-Boot's prompt reads (reads), which write no boot command, no default and no U-Boot environment" >&2
        exit 2
        ;;
    esac
    case ${OK3572_EXPECT:-end} in
    end | watchdog) ;;
    *) echo "board.sh ok3572-c: OK3572_EXPECT='$OK3572_EXPECT': end (the image ends by its own PSCI reset, the default) or watchdog (it must end by WDT0's reset)" >&2; exit 2 ;;
    esac
}

# ---- ok3572-c: the typed one-shot from /userdata ------------------------------------
# The Forlinx OK3572-C's route (the header's paragraph; docs/notes/
# pre-study-ok3572-c.md, section 2.4), in run_imx95_typed's order: the console
# probed (one client at a time: a busy bridge is waited for), the board lease,
# the pre-checks, /userdata read from /proc/mounts (it must be MMC_PART: the
# Buildroot image has no findmnt), the image staged there and read back by
# sha256 from the eMMC, the helper started on the console, "sync; reboot".
# The helper types the route (OK3572_CON's header) and its scan is the boot
# verdict. The cycle is over when the console shows Linux from a new cycle;
# then ssh must answer from a new boot (a new boot_id) with the kernel it ran
# before, and the staged file is removed.
# Bounds: RUN_BOUND is the image's own (its marker's lifetime_s, after which
# nothing feeds WDT0, plus 90 s for WDT0's longest period), OK3572_BOOT_ALLOW
# is added for Linux's shutdown, the boot chain and the load, counted from the
# reboot, then RETURN_BOUND for ssh. A board that is not back by then is
# NEEDS-PERSON, rc 5, and nothing more is sent; it is brought back by a power
# cycle through ok3572-c-kvm-power (the session holding it) or at the carrier's
# power switch.
# reads (OK3572_READS=1) is the same cycle with the helper's "reads" mode
# instead of the one-shot: nothing staged, /userdata not touched, the reads'
# answers saved into the run directory (in the file mode cut from the
# console afterwards by reads-split), and RUN_BOUND 120 s by default (the
# reads, and one of them that never gives the prompt back: NEXT_BOUND).
OK3572_CON=$HERE/ok3572_uboot_console.py

OK3572_BOOT_ALLOW=120

# added in the file mode (BOARD_UART=file:<path>): the time the session agent
# may take to type the three lines through the console's serial server
OK3572_AGENT_TYPING=300

OK3572_BACK=0

# OK3572_IMAGE_CONSOLE=pstore (the file mode only): the image's console is
# read from the board's Linux after the cycle, /sys/fs/pstore/
# console-ramoops-0, where the image's copy of it is
# (CONFIG_YAKOGL_OK3572_C_PSTORE_CONSOLE, ok3572_c_pstore.c), into
# image-console.txt; the console file then needs only U-Boot's part up to the
# go (docs/notes/ok3572-c-uboot-route.md, "The image's console through
# pstore"), and the cycle is over when ssh answers from a new boot. Unset:
# the whole console comes through the file, as before.
OK3572_IMAGE_CONSOLE=${OK3572_IMAGE_CONSOLE:-}

ok3572_con() { python3 -I "$OK3572_CON" "$@"; }

# ok3572_scan DIR: the helper's scan of DIR's console.ts: sets bv (its
# verdict word), scan (its line) and OK3572_BACK (1: Linux came back)
ok3572_scan() {
    local d=$1 er img=() ch=()
    er=$(mget end_re "$d")
    # the image's console from pstore (OK3572_IMAGE_CONSOLE=pstore): read
    # after ssh answered from a new boot, it stands for the console after go
    [ ! -f "$d/image-console.txt" ] || img=(--image "$d/image-console.txt")
    # a row of a chain (ok3572-c chain): its end line is its end, the next
    # cycle is the next row's
    [ "$(mget chained "$d")" != 1 ] || ch=(--chained)
    if [ -n "$er" ]; then
        scan=$(ok3572_con scan "$d/console.ts" --end-re "$er" "${img[@]+"${img[@]}"}" "${ch[@]+"${ch[@]}"}" 2>/dev/null)
    else
        scan=$(ok3572_con scan "$d/console.ts" "${img[@]+"${img[@]}"}" "${ch[@]+"${ch[@]}"}" 2>/dev/null)
    fi
    bv=$(sed -n 's/^ok3572-scan: verdict=\([a-z_]*\) .*/\1/p' <<<"$scan" | head -1)
    bv=${bv:-scan_failed}
    if ok3572_con scan "$d/console.ts" --back "${img[@]}" 2>/dev/null; then OK3572_BACK=1; else OK3572_BACK=0; fi
}

# ok3572_uart_free: BOARD_UART is a bridge that accepts and is not busy (a
# busy one is waited for, 10 tries 6 s apart), or a local device nobody holds
ok3572_uart_free() {
    local rc try
    [[ $BOARD_UART == rfc2217://* ]] && die "BOARD_UART: tools/ok3572_uboot_console.py types through a host:port bridge (raw TCP) or a local device; an rfc2217:// console has no typed client" 2
    if ! uart_is_bridge; then pi4_uart_free; return; fi
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py probe $(uart_shown)   # the bridge must accept and not be busy (a busy one is waited for)"
        return 0
    fi
    for try in 1 2 3 4 5 6 7 8 9 10; do
        rc=0
        ok3572_con probe "$BOARD_UART" || rc=$?
        [ "$rc" = 0 ] && return 0
        if [ "$rc" = 4 ] || [ "$rc" = 5 ]; then [ "$try" -lt 10 ] && sleep 6; else break; fi
    done
    case $rc in
    3) die "BOARD_UART bridge refused or unreachable" ;;
    4) die "BOARD_UART bridge is busy (another client holds it) after $try tries" ;;
    *) die "BOARD_UART bridge probe failed (rc $rc) after $try tries" ;;
    esac
}

# ok3572_where: STAGE_DIR's mount point is MMC_PART (ext4), read from
# /proc/mounts; sets UB_DIR (STAGE_DIR as U-Boot names it) and MMC_FREE
ok3572_where() {
    local m mnt=${STAGE_DIR%/*}
    bget m "awk -v m=$mnt '\$2 == m { print \$1, \$3 }' /proc/mounts" "$MMC_PART ext4" || die "cannot read /proc/mounts on the board"
    [ "$m" = "$MMC_PART ext4" ] ||
        die "$mnt is '$m', not $MMC_PART ext4 (U-Boot's mmc $NB_MMC): U-Boot would not find the image there (nothing was written)"
    UB_DIR=${STAGE_DIR#"$mnt"}
    meta mmc_where "$STAGE_DIR = mmc $NB_MMC $UB_DIR ($MMC_PART)"
    bget MMC_FREE "df -P -B1 $mnt | awk 'NR == 2 { print \$4 }'" 999999999999 || die "df on the board failed"
    MMC_FREE=${MMC_FREE// /}
    [[ $MMC_FREE =~ ^[0-9]+$ ]] || die "cannot read the free space of $mnt ('$MMC_FREE')"
    [ "$MMC_FREE" -ge $((2 * IMG_SIZE)) ] || die "$mnt has $MMC_FREE bytes free, less than twice the image ($IMG_SIZE)"
    b "mkdir -p $STAGE_DIR" || die "cannot make $STAGE_DIR"
}

# ok3572_lifetime IMAGE: the seconds the image feeds WDT0 (its marker's lifetime_s), 60 without one
ok3572_lifetime() {
    local l
    l=$(grep -aoE 'yakogl-wdt: ok3572_c WDT0 armed at boot; top [0-9]+; lifetime_s [0-9]+' "$1" 2>/dev/null | head -1)
    echo "${l##* }" | grep -E '^[0-9]+$' || echo 60
}

run_ok3572_typed() {
    local file path md5 size lines st el up="" rcc="" er="" cyc kern0 kern1="" boot1="" reads=0
    [ "$VERB" != reads ] || reads=1
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console (raw TCP), or the local serial device: the typed one-shot is the route}"
    UCAP=1
    if [ "$reads" = 1 ]; then RUN_BOUND=${RUN_BOUND:-120}; fi
    RUN_BOUND=${RUN_BOUND:-$(($(ok3572_lifetime "${IMG:-}") + 90))}; RETURN_BOUND=${RETURN_BOUND:-180}
    # the file mode: the session agent types the lines through the console's
    # serial server, one tool call per chunk, which takes minutes, not seconds
    if uart_is_file; then OK3572_BOOT_ALLOW=$((OK3572_BOOT_ALLOW + OK3572_AGENT_TYPING)); fi
    case $OK3572_IMAGE_CONSOLE in
    '') ;;
    pstore) uart_is_file || die "OK3572_IMAGE_CONSOLE=pstore is for the file mode (BOARD_UART=file:<path>)" 2 ;;
    *) die "OK3572_IMAGE_CONSOLE='$OK3572_IMAGE_CONSOLE': pstore, or unset" 2 ;;
    esac
    cyc=$((RUN_BOUND + OK3572_BOOT_ALLOW))
    HOLD_MAX=${HOLD_MAX:-$((cyc + RETURN_BOUND + 300))}
    er=${BOARD_END_RE:-}
    meta run_bound "$RUN_BOUND s from the go, $cyc s from the reboot to Linux in the console, then $RETURN_BOUND s for ssh"
    if [ -n "$er" ]; then meta end_re "$er"; fi
    meta expect "${OK3572_EXPECT:-end}"
    TOKEN=$(printf '%s' "$NAME-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
    file="once-$TOKEN.bin"
    if [ "$PROBE" = 1 ]; then
        md5=d41d8cd98f00b204e9800998ecf8427e; size=1   # nothing staged: U-Boot's ext4load finds no file
    else
        md5=$(md5sum "$IMG" | cut -d' ' -f1); size=$IMG_SIZE
    fi
    meta token "$TOKEN"
    meta route typed
    if [ "$reads" = 1 ]; then
        meta reads 1
        note "$NAME: route typed, U-Boot's prompt reads only (tools/ok3572_uboot_console.py reads), reset at the end"
    else
        meta image_md5 "$md5"
        note "$NAME: route typed source mmc $NB_MMC token $TOKEN expect ${OK3572_EXPECT:-end}"
    fi

    # 2. the console, then the board
    if uart_is_file; then console_file_check; else ok3572_uart_free; fi
    take_lock
    bget kern0 'uname -r' DRY-KERNEL || die "the board's Linux does not answer"
    meta kernel_before "$kern0"
    common_prechecks
    if [ "$reads" = 1 ]; then
        # nothing is staged: /userdata is neither read nor written
        lines=$(ok3572_con reads-lines 2>&1) || die "tools/ok3572_uboot_console.py gives no reads: $lines" 2
    else
        ok3572_where
        if [ "$DRY" = 1 ]; then
            b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
        else
            st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
            [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand"
        fi
        path=$UB_DIR/$file
        # the lines the helper will type, checked by it before anything changes
        lines=$(ok3572_con lines "$path" "$size" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
            die "tools/ok3572_uboot_console.py refuses the one-shot's lines: $lines" 2
    fi

    ARMED=0
    REBOOTED=0
    UB_FILE=$file
    trap uboot_on_exit EXIT

    # 3. the stage: written to /userdata, read back from the eMMC
    if [ "$reads" = 1 ]; then :   # nothing staged
    elif [ "$PROBE" = 1 ]; then note "probe: $file is deliberately not staged"; else mmc_stage "$file"; fi

    # 4. the helper: the capture, the stop, the typed lines
    if [ "$reads" = 1 ] && [ "$DRY" = 1 ]; then
        if uart_is_file; then
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py follow <BOARD_UART> <rundir>/console.raw <rundir>/console.ts 2> <rundir>/typed.log &   # the session agent types <rundir>/typed-lines.txt"
        else
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py reads $(uart_shown) <rundir>/console.raw <rundir>/console.ts <rundir> 2> <rundir>/typed.log &"
        fi
        echo "    from 'Loading Environment' the space key until 'Hit key to stop autoboot', then '0' at the menu; at the '=> ' prompt, one line at a time, each answer up to the next prompt saved as <rundir>/uboot-read-<n>-<command>.txt:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    reset on every path: all answered, an answer without its prompt, a refused line, an error, a stop; nothing is typed after it"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and every partition stay as they are"
    elif [ "$reads" = 1 ] && uart_is_file; then
        printf '%s\n' "$lines" > "$RD/typed-lines.txt"
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$RD/console.raw" "$RD/console.ts" 2> "$RD/typed.log" &
        CAP=$!
        sleep 1
        kill -0 "$CAP" 2>/dev/null || { CAP=; die "tools/ok3572_uboot_console.py follow ended at once: $(tail -1 "$RD/typed.log" 2>/dev/null)"; }
        meta console_capture file
        meta console "console file (BOARD_UART=file:, appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): console.raw, console.ts; console.txt derived; the answers cut by reads-split"
        note "file mode: type the lines of $RD/typed-lines.txt at U-Boot's prompt, each after the previous answer's prompt, and reset last on every path (an answer that does not end, a mistyped line): nothing else, nothing after reset"
    elif [ "$reads" = 1 ]; then
        python3 -I "$OK3572_CON" reads "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$RD" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py reads); console.txt derived"
    elif [ "$DRY" = 1 ]; then
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path $size $md5 --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        echo "    from 'Loading Environment' the helper sends the space key until 'Hit key to stop autoboot', then '0' at the menu; at the '=> ' prompt it types, one line at a time:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"$lines"
        echo "    go only when ext4load read $size bytes and U-Boot's md5 is $md5; else, and when the prompt or a line's answer does not come, reset"
        echo "    nothing else is typed: U-Boot's stored environment, its boot command and every partition but /userdata stay as they are"
    elif uart_is_file; then
        # the file mode: the helper only follows the file; the session agent
        # types these lines (and nothing else) through the serial server
        printf '%s\n' "$lines" > "$RD/typed-lines.txt"
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$RD/console.raw" "$RD/console.ts" 2> "$RD/typed.log" &
        CAP=$!
        sleep 1
        kill -0 "$CAP" 2>/dev/null || { CAP=; die "tools/ok3572_uboot_console.py follow ended at once: $(tail -1 "$RD/typed.log" 2>/dev/null)"; }
        meta console_capture file
        meta console "console file (BOARD_UART=file:, the leased console's serial_read replies appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): console.raw, console.ts; console.txt derived"
        [ "$OK3572_IMAGE_CONSOLE" != pstore ] ||
            meta image_console "pstore: the image's console as the board's Linux kept it after the cycle (/sys/fs/pstore/console-ramoops-0), image-console.txt; the console file holds U-Boot's part to the go"
        note "file mode: the lines to type at U-Boot's prompt are in $RD/typed-lines.txt (the last one, reset, only when a line's answer is wrong)"
    else
        # python3 itself in the background (stop_cap's SIGTERM must reach the helper)
        python3 -I "$OK3572_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "$size" "$md5" --part "$NB_MMC" --addr "$YAKO_ADDR" \
            --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        CAP=$!
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py); console.txt derived"
    fi

    # 5. reboot; the ssh session ends with it
    b "sync; reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    if [ "$DRY" = 1 ]; then
        if [ "$OK3572_IMAGE_CONSOLE" = pstore ]; then
            echo "DRY host\$ wait for ssh from a new boot with kernel DRY-KERNEL, <= $((cyc + RETURN_BOUND)) s from the reboot (the image's console comes from pstore, not the console file)"
            echo "DRY board\$ cat /sys/fs/pstore/console-ramoops-0   # > <rundir>/image-console.txt"
        else
            echo "DRY host\$ wait until python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle): the image's run <= $RUN_BOUND s (RUN_BOUND) + $OK3572_BOOT_ALLOW s for the reboot, U-Boot and the load, <= $cyc s from the reboot; then ssh from a new boot with kernel DRY-KERNEL, <= $RETURN_BOUND s more"
        fi
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        [ "$PROBE" = 1 ] || b "rm -f $STAGE_DIR/$file"
        if [ "$reads" = 1 ] && uart_is_file; then
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py reads-split <rundir>/console.ts <rundir>   # the answers from the console"
        fi
        [ "$reads" = 0 ] || echo "DRY host\$ verdict reads_ok: <rundir>/uboot-reads.txt says every read answered and reset typed, and Linux came back"
        echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts${er:+ --end-re '$er'}   # the boot verdict (OK3572_EXPECT=${OK3572_EXPECT:-end})"
        echo "DRY host\$   # no ssh within the bounds: NEEDS-PERSON (a power cycle through ok3572-c-kvm-power by the session holding it, or the carrier's power switch), rc 5, nothing more is sent"
        exit 0
    fi

    # 6. the cycle is over: Linux in the console from a new cycle, then ssh from a new boot
    until [ "$OK3572_IMAGE_CONSOLE" = pstore ] || ok3572_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ $(($(date +%s) - T_REBOOT)) -gt "$cyc" ]; then meta cycle "no Linux in the console within $cyc s"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 2
    done
    meta t_linux "$(date +%s)"
    while :; do
        sleep 3
        el=$(($(date +%s) - T_REBOOT))
        boot1=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)
        if [ -n "$boot1" ] && [ "$boot1" != "$BOOT0" ]; then break; fi
        if [ "$el" -gt $((cyc + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ "$rcc" = 5 ]; then
        # the same boot still answering is a reboot that never happened
        [ -z "$boot1" ] || meta up "$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null)"
        meta rc_cycle 5
        meta needs_person "Linux did not answer from a new boot within $((cyc + RETURN_BOUND)) s of the reboot; the board needs a power cycle"
        note "NEEDS-PERSON: Linux did not answer from a new boot within $((cyc + RETURN_BOUND)) s of the reboot: the OK3572-C needs a power cycle, through ok3572-c-kvm-power by the session that holds it, or at the carrier's power switch. Nothing more is sent. Do not retry." >&2
    else
        meta back 1
        up=$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null); [ -n "$up" ] && meta up "$up"
        kern1=$(b 'uname -r' 2>/dev/null)
        meta kernel_after "$kern1"
        [ "$kern1" = "$kern0" ] || note "warning: the kernel after the cycle is '$kern1', before it '$kern0'" >&2
        if [ "$OK3572_IMAGE_CONSOLE" = pstore ]; then
            if b 'cat /sys/fs/pstore/console-ramoops-0' > "$RD/image-console.txt"; then
                meta image_console_bytes "$(wc -c < "$RD/image-console.txt" | tr -d ' ')"
            else
                rm -f "$RD/image-console.txt"
                meta image_console_bytes "none: /sys/fs/pstore/console-ramoops-0 not read"
            fi
        fi
    fi
    stop_cap

    # 7. the console derived, the stage removed
    console_from_ts
    if [ "$reads" = 1 ] && uart_is_file; then
        ok3572_con reads-split "$RD/console.ts" "$RD" > /dev/null 2>> "$RD/typed.log" || true
    fi
    if [ -n "${MMC_STAGED:-}" ]; then
        if [ "$rcc" = 5 ]; then
            meta cleanup "not done: Linux not back ($MMC_STAGED left on /userdata)"
        elif b "rm -f $MMC_STAGED && ! test -e $MMC_STAGED"; then
            meta cleanup "$MMC_STAGED removed (read back)"
        else
            meta cleanup "$MMC_STAGED NOT removed"
            note "warning: $MMC_STAGED was not removed" >&2
        fi
    fi
    finish
}

# ---- ok3572-c chain: the rows of a tree chained at U-Boot's prompt -----------------
#   tools/board.sh [--dry-run] ok3572-c chain <logdir> <image> <label> [<image> <label>...]
# The per-row run (run_ok3572_typed) reboots Linux for every image: Linux
# stages it, reboots, the image runs and resets, U-Boot boots Linux again,
# and the next row starts over. In the first dEQP sessions on the board
# nearly all of a row's board time went to Linux going down and coming up,
# not to the tests (those records' back_after). chain removes that: in one
# Linux session every row's image is staged under STAGE_DIR (/userdata/yakogl, once-<token>.bin each, read back
# by sha256 as run's), the free space checked first for all of them
# (ok3572_chain_space: refused, rc 2, when they do not fit), and Linux
# reboots once. Row 1 is the per-row run's one-shot (the stop, ext4load,
# md5sum, go; reset on a wrong answer). Each image ends in its PSCI
# SYSTEM_RESET, which brings U-Boot back: as soon as a row's end line is in
# its console, the next row's helper is started on the console (the bridge
# takes one client: the row's own helper is stopped first; in the file mode
# the next follower starts before the last one stops) and does that row's
# one-shot in the new cycle. After the last row's end, or a row that did not
# end by its end line (a refusal, U-Boot not stopped, WDT0, a helper that
# ended), nothing is typed: U-Boot boots Linux as it does after every run,
# ssh must answer from a new boot, and every staged file is removed (read
# back). Every limit of run holds: only STAGE_DIR is written, nothing is
# stored in U-Boot, every typed path ends in go or reset (the helper's own:
# each row's lines are run's four), and a board not back is NEEDS-PERSON,
# rc 5, with the stage left and named (the next run and chain refuse on it).
# Each row has run's own run directory <logdir>/<YYYYMMDD-HHMM>-<label>-<sha8>,
# made when its cycle starts (meta.txt, console.raw/.ts/.txt, INDEX.txt and
# its verdict line; chained=1 for a row whose next cycle was the next row's:
# its scan is the helper's scan --chained). A row the chain did not reach
# gets no directory. <logdir>/chain-<YYYYMMDD-HHMMSS>/ holds the chain's own
# record: meta.txt (the staging), chain.txt (one line per row: its outcome)
# and typed-lines-<nn>-<label>.txt, the lines of each row in typed order,
# reset last. In the file mode (BOARD_UART=file:<path>) the session agent
# stops the autoboot and types typed-lines.txt of each row's directory as
# the row starts (the same lines). Exit: 0 every row done, 4 a row not done
# or rows left (the next chain goes on from the first of them), 5
# NEEDS-PERSON, 2/3 refused before the reboot (nothing left staged).
# OK3572_EXPECT=watchdog is run's alone (a chained row ends by its own reset).

# ok3572_chain_space FREE TOTAL LARGEST: 0 when FREE bytes hold every image
# of the chain (TOTAL) and the .part copy of the largest; else 1 and why
ok3572_chain_space() {
    local need=$(($2 + $3))
    [ "$1" -lt "$need" ] || return 0
    echo "$STAGE_DIR has $1 bytes free, less than the chain's images ($2 bytes) and the copy of the largest ($3): $need; chain fewer rows (tools/cts/ok3572-deqp-images.sh --chain --batch N)"
    return 1
}

# ok3572_chain_on_exit: a chain that ends before its reboot removes every
# image it staged; then uboot_on_exit
ok3572_chain_on_exit() {
    local f
    if [ "${REBOOTED:-0}" = 0 ] && [ ${#C_STAGED[@]} != 0 ]; then
        for f in "${C_STAGED[@]}"; do b "rm -f $f $f.part" && note "removed $f (no reboot)" >&2; done
    fi
    MMC_STAGED=
    uboot_on_exit
}

# ok3572_chain_open K: row K's run directory (RD) and its meta.txt
ok3572_chain_open() {
    local k=$1
    RD="$LOGDIR/$(date +%Y%m%d-%H%M)-${C_LAB[k]}-${C_SHA[k]:0:8}"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir $LOGDIR/<YYYYMMDD-HHMM>-${C_LAB[k]}-${C_SHA[k]:0:8}   # row $((k + 1)) of ${#C_LAB[@]}: meta.txt, console.raw, console.ts${C_FILEMODE:+, typed-lines.txt}"
        return 0
    fi
    mkdir "$RD" 2>/dev/null || return 1
    meta board "$BOARD"
    meta boot "$BOOT"
    meta name "${C_LAB[k]}"
    meta probe 0
    meta image "$(basename "${C_IMG[k]}")"
    meta image_sha256 "${C_SHA[k]}"
    meta image_size "${C_SIZE[k]}"
    meta footprint "${C_FOOT[k]}"
    meta image_build "${C_BUILD[k]}"
    meta image_zephyr "${C_ZEPHYR[k]}"
    meta started "$(date '+%F %T')"
    meta run_bound "${C_RB[k]} s from the go, $((C_RB[k] + OK3572_BOOT_ALLOW)) s from the row's start to its end line, then $RETURN_BOUND s for ssh"
    meta expect end
    meta token "${C_TOK[k]}"
    meta route typed
    meta image_md5 "${C_MD5[k]}"
    meta chain "row $((k + 1)) of ${#C_LAB[@]} ($CD)"
    meta kernel_before "$C_KERN0"
    [ -z "${BOARD_END_RE:-}" ] || meta end_re "$BOARD_END_RE"
    meta staged "$STAGE_DIR/${C_FILE[k]} on the eMMC, read back equal (the chain's staging)"
    # the row's start: the previous row's end line (row 1's: the reboot,
    # written after it, so that a refusal before it reads as one)
    [ "$k" = 0 ] || meta t_reboot "$(date +%s)"
    [ -z "$C_FILEMODE" ] || printf '%s\n' "${C_LINES[k]}" > "$RD/typed-lines.txt"
}

# ok3572_chain_helper K: row K's helper on the console into RD
ok3572_chain_helper() {
    local k=$1 path
    path=$UB_DIR/${C_FILE[k]}
    if [ "$DRY" = 1 ]; then
        if [ -n "$C_FILEMODE" ]; then
            [ "$k" != 0 ] || echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py follow <BOARD_UART> <chaindir>/console.raw <chaindir>/console.ts 2> <chaindir>/typed.log &   # one follower for the chain; each row's console.ts is cut from it at the end lines"
            echo "DRY host\$   # the session agent stops the autoboot and types <rundir>/typed-lines.txt"
        else
            echo "DRY host\$ python3 -I tools/ok3572_uboot_console.py oneshot $(uart_shown) <rundir>/console.raw <rundir>/console.ts $path ${C_SIZE[k]} ${C_MD5[k]} --part $NB_MMC --addr $YAKO_ADDR --window $(printf '0x%x' $((LOAD_END - YAKO_ADDR))) 2> <rundir>/typed.log &"
        fi
        echo "    at U-Boot's prompt, one line at a time:"
        while IFS= read -r st; do echo "    typed: $st"; done <<<"${C_LINES[k]}"
        echo "    go only when ext4load read ${C_SIZE[k]} bytes and U-Boot's md5 is ${C_MD5[k]}; else, and when the prompt or a line's answer does not come, reset; nothing after it"
        return 0
    fi
    if [ -n "$C_FILEMODE" ]; then
        # one follower for the whole chain (into the chain's directory): a
        # row's console.ts is cut from it at the end lines (ok3572_chain_view),
        # so a chunk of the file that holds one row's end and the next row's
        # U-Boot banner loses neither
        meta console_capture file
        meta console "console file (BOARD_UART=file:, appended by the caller through tools/console_unescape.py; the caller typed typed-lines.txt through the console's serial server): the chain's console.raw and console.ts in $(basename "$CD"), this row's console.ts cut from it at the previous row's end line; console.txt derived"
        note "${C_LAB[k]}: file mode: stop the autoboot and type the lines of $RD/typed-lines.txt (reset last, only when a line's answer is wrong)"
        [ "$k" = 0 ] || return 0
        python3 -I "$OK3572_CON" follow "$(uart_file)" "$CD/console.raw" "$CD/console.ts" 2> "$CD/typed.log" &
    else
        python3 -I "$OK3572_CON" oneshot "$BOARD_UART" "$RD/console.raw" "$RD/console.ts" "$path" "${C_SIZE[k]}" "${C_MD5[k]}" --part "$NB_MMC" \
            --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2> "$RD/typed.log" &
        meta console "typed: console.raw, console.ts, typed.log (tools/ok3572_uboot_console.py); console.txt derived"
    fi
    CAP=$!
}

# ok3572_chain_view [end]: the file mode's row capture: RD/console.ts is the
# chain's console.ts from line C_CUT + 1 on (with "end", up to the row's end
# line, and C_CUT moves past it); the bridge's rows have their own capture
OK3572_END_RX='ok3572_c: .*PSCI SYSTEM_RESET at [0-9]+ ms'

ok3572_chain_view() {
    local e
    [ -n "$C_FILEMODE" ] || return 0
    if [ "${1:-}" = end ]; then
        e=$(awk -v c="$C_CUT" -v rx="$OK3572_END_RX" 'NR > c && $0 ~ rx { print NR; exit }' "$CD/console.ts")
        if [ -n "$e" ]; then
            sed -n "$((C_CUT + 1)),${e}p" "$CD/console.ts" > "$RD/console.ts"
            C_CUT=$e
            return 0
        fi
    fi
    tail -n +$((C_CUT + 1)) "$CD/console.ts" > "$RD/console.ts" 2>/dev/null
    return 0
}

# ok3572_chain_close K RCC: row K's record (its own verdict line and INDEX.txt,
# finish in a subshell: it exits); C_RC[K] its exit code
ok3572_chain_close() {
    local k=$1
    console_from_ts
    (finish)
    C_RC[k]=$?
    printf '%s\t%s\t%s\n' "${C_LAB[k]}" "${C_OUT[k]}" "${RD##*/}" >> "$CD/chain.txt"
}

cmd_chain() {
    local k n img lab x total=0 largest=0 st lines cyc t0 now i out rcc="" boot1="" el up kern1 rc=0 last=-1 cyc_end f left=0 clean=""
    [ $# -ge 3 ] && [ $((($# - 1) % 2)) = 0 ] || usage
    [ "${OK3572_EXPECT:-end}" = end ] || die "chain: OK3572_EXPECT=watchdog is run's (one row): a chained row ends by its own PSCI reset" 2
    [ -z "$OK3572_IMAGE_CONSOLE" ] || die "chain: OK3572_IMAGE_CONSOLE=pstore is run's: no Linux boots between chained rows to read pstore" 2
    LOGDIR=$1
    shift
    C_IMG=() C_LAB=() C_SHA=() C_SIZE=() C_MD5=() C_FOOT=() C_BUILD=() C_ZEPHYR=() C_RB=() C_TOK=() C_FILE=() C_LINES=() C_OUT=() C_RC=() C_STAGED=()
    while [ $# -ge 2 ]; do
        img=$1 lab=$2
        shift 2
        [[ $lab =~ ^[A-Za-z0-9_-]+$ ]] || die "name '$lab': letters, digits, _ and - only" 2
        for x in "${C_LAB[@]+"${C_LAB[@]}"}"; do [ "$x" != "$lab" ] || die "chain: row $lab is named twice" 2; done
        check_image "$img"
        C_IMG+=("$img") C_LAB+=("$lab") C_SHA+=("$IMG_SHA") C_SIZE+=("$IMG_SIZE") C_FOOT+=("${footprint:-none}")
        C_BUILD+=("$IMG_BUILD") C_ZEPHYR+=("$IMG_ZEPHYR") C_MD5+=("$(md5sum "$img" | cut -d' ' -f1)")
        C_RB+=("${RUN_BOUND:-$(($(ok3572_lifetime "$img") + 90))}")
        x=$(printf '%s' "$lab-${IMG_SHA:0:16}-$(date +%s)" | tr -c 'A-Za-z0-9._-' '_')
        C_TOK+=("$x") C_FILE+=("once-$x.bin")
        total=$((total + IMG_SIZE))
        [ "$IMG_SIZE" -le "$largest" ] || largest=$IMG_SIZE
    done
    n=${#C_LAB[@]}
    need_board
    if [ "$DRY" = 1 ]; then BOARD_UART=${BOARD_UART:-'<BOARD_UART>'}; fi
    : "${BOARD_UART:?set BOARD_UART=host:port of the serial bridge of the console (raw TCP), the local serial device, or file:<path>: the typed one-shot is the route}"
    UCAP=1
    RETURN_BOUND=${RETURN_BOUND:-180}
    C_FILEMODE= C_CUT=0
    if uart_is_file; then C_FILEMODE=1; OK3572_BOOT_ALLOW=$((OK3572_BOOT_ALLOW + OK3572_AGENT_TYPING)); fi
    HOLD_MAX=0
    for k in "${!C_LAB[@]}"; do HOLD_MAX=$((HOLD_MAX + C_RB[k] + OK3572_BOOT_ALLOW + 60)); done
    HOLD_MAX=$((HOLD_MAX + RETURN_BOUND + 300))
    NAME=chain
    # the chain's own record directory (no run directory's name: tally and the
    # tree's tools pass it by)
    CD=$LOGDIR/chain-$(date +%Y%m%d-%H%M%S)
    RD=$CD
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $LOGDIR/chain-<YYYYMMDD-HHMMSS>   # meta.txt, chain.txt, typed-lines-<nn>-<label>.txt"
    else
        [ -e "$CD" ] && die "$CD exists: a record is never overwritten"
        mkdir -p "$CD" || die "cannot create $CD"
        RD_MADE=1
    fi
    meta board "$BOARD"
    meta chain_rows "${C_LAB[*]}"
    meta chain_bytes "$total"
    meta started "$(date '+%F %T')"
    note "chain of $n rows (${C_LAB[*]}): $total bytes to stage on $STAGE_DIR, one reboot of Linux, the rows chained at U-Boot's prompt"

    # 1. the console, then the board
    if [ -n "$C_FILEMODE" ]; then console_file_check; else ok3572_uart_free; fi
    take_lock
    bget C_KERN0 'uname -r' DRY-KERNEL || die "the board's Linux does not answer"
    common_prechecks
    IMG_SIZE=$largest
    ok3572_where
    out=$(ok3572_chain_space "$MMC_FREE" "$total" "$largest") || die "$out (nothing was written)" 2
    meta chain_space "$MMC_FREE bytes free, $total staged, $largest for the copy"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ the free space of $STAGE_DIR must hold the chain's $total bytes and the copy of the largest image ($largest bytes): else rc 2, nothing written"
        b "ls $STAGE_DIR/once-*.bin 2>/dev/null   # must print nothing"
    else
        st=$(b "ls $STAGE_DIR/once-*.bin 2>/dev/null")
        [ -z "$st" ] || die "$STAGE_DIR holds a one-shot image of a run that did not clean up ($st): look at it, remove it by hand" 2
    fi
    # the lines of every row, checked by the helper before anything changes
    for k in "${!C_LAB[@]}"; do
        lines=$(ok3572_con lines "$UB_DIR/${C_FILE[k]}" "${C_SIZE[k]}" "${C_MD5[k]}" --part "$NB_MMC" --addr "$YAKO_ADDR" --window "$(printf '0x%x' $((LOAD_END - YAKO_ADDR)))" 2>&1) ||
            die "tools/ok3572_uboot_console.py refuses the lines of ${C_LAB[k]}: $lines" 2
        C_LINES+=("$lines")
        f=$(printf 'typed-lines-%02d-%s.txt' $((k + 1)) "${C_LAB[k]}")
        if [ "$DRY" = 1 ]; then echo "DRY host\$ $f: $(tr '\n' '|' <<<"$lines")"; else printf '%s\n' "$lines" > "$CD/$f"; fi
    done

    REBOOTED=0
    trap ok3572_chain_on_exit EXIT

    # 2. the stage: every image written to /userdata, read back from the eMMC
    for k in "${!C_LAB[@]}"; do
        IMG=${C_IMG[k]} IMG_SHA=${C_SHA[k]}
        mmc_stage "${C_FILE[k]}"
        C_STAGED+=("$MMC_STAGED")
    done

    # 3. row 1's directory and helper, then the reboot
    if ! ok3572_chain_open 0; then die "$RD exists: a record is never overwritten (nothing changed on the board but the stage, removed)"; fi
    ok3572_chain_helper 0
    if [ "$DRY" != 1 ]; then
        sleep 3
        if ! kill -0 "$CAP" 2>/dev/null; then
            wait "$CAP"; st=$?
            CAP=
            die "tools/ok3572_uboot_console.py ended before the reboot (rc $st): $(tail -1 "$RD/typed.log" 2>/dev/null)"
        fi
    fi
    RD_CHAIN_FIRST=$RD
    RD=$CD
    b "sync; reboot" || true
    REBOOTED=1
    T_REBOOT=$(date +%s)
    meta t_reboot "$T_REBOOT"
    RD=$RD_CHAIN_FIRST
    meta t_reboot "$T_REBOOT"

    if [ "$DRY" = 1 ]; then
        for k in "${!C_LAB[@]}"; do
            [ "$k" = 0 ] && continue
            echo "DRY host\$ wait until row $k's console has its end line (ok3572_c: ...: PSCI SYSTEM_RESET at ...): <= ${C_RB[k - 1]} s (RUN_BOUND) + $OK3572_BOOT_ALLOW s from the row's start; then stop its helper, the next row in the new cycle"
            ok3572_chain_open "$k"
            ok3572_chain_helper "$k"
        done
        echo "DRY host\$ after the last row's end line, or a row that did not end by it (reset typed, U-Boot not stopped, WDT0, the helper ended): nothing is typed, U-Boot boots Linux"
        echo "DRY host\$ wait until python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --back (Linux from a new cycle), then ssh from a new boot with kernel DRY-KERNEL, <= $RETURN_BOUND s more"
        echo "DRY host\$ kill -TERM <the helper>   # the capture ends"
        b "rm -f ${C_STAGED[*]} && ! ls $STAGE_DIR/once-*.bin 2>/dev/null"
        echo "DRY host\$ each row's verdict: python3 -I tools/ok3572_uboot_console.py scan <rundir>/console.ts --chained (a row followed by the next row's cycle), the last row's without --chained"
        echo "DRY host\$   # no ssh within the bounds: NEEDS-PERSON (a power cycle through ok3572-c-kvm-power by the session holding it, or the carrier's power switch), rc 5, the stage left and named, nothing more is sent"
        exit 0
    fi

    # 4. the rows: each one's end line starts the next one's helper
    k=0
    t0=$T_REBOOT
    while :; do
        cyc=$((C_RB[k] + OK3572_BOOT_ALLOW))
        out=
        i=0
        while :; do
            ok3572_chain_view
            if grep -aqE "$OK3572_END_RX" "$RD/console.ts" 2>/dev/null; then out=end; break; fi
            if [ $((i % 10)) = 0 ] && ok3572_con scan "$RD/console.ts" --back 2>/dev/null; then out=linux; break; fi
            if ! kill -0 "$CAP" 2>/dev/null; then out=helper; break; fi
            if [ $(($(date +%s) - t0)) -gt "$cyc" ]; then out=timeout; break; fi
            i=$((i + 1))
            sleep 0.2
        done
        meta chain_outcome "$out"
        if [ "$out" = end ] && [ $((k + 1)) -lt "$n" ]; then
            # the next row in the new cycle: its helper on the console first
            # (the file mode's follower goes on: the row's lines are cut at its end line)
            ok3572_chain_view end
            local prev=$RD pcap=$CAP
            if [ -z "$C_FILEMODE" ]; then stop_cap; fi
            if ! ok3572_chain_open $((k + 1)); then
                # no directory for the next row: nothing is typed, Linux boots
                RD=$prev CAP=$pcap
                C_OUT[k]="end; row $((k + 2)) not started: its run directory exists"
                cyc_end=$(($(date +%s) + OK3572_BOOT_ALLOW))
                break
            fi
            ok3572_chain_helper $((k + 1))
            local ncap=$CAP nrd=$RD
            CAP=$pcap RD=$prev
            meta chained 1
            meta back 1
            meta t_back "$(date +%s)"
            C_OUT[k]="end; the next cycle is row $((k + 2))'s"
            ok3572_chain_close "$k"
            CAP=$ncap RD=$nrd
            k=$((k + 1))
            t0=$(date +%s)
            continue
        fi
        case "$out" in
        end) C_OUT[k]="end; the last row: Linux boots" ;;
        linux) C_OUT[k]="Linux boots after it: the chain ends here" ;;
        helper) C_OUT[k]="its helper ended ($(tail -1 "$RD/typed.log" 2>/dev/null)): nothing typed, Linux boots" ;;
        timeout) C_OUT[k]="no end line and no Linux within $cyc s" ;;
        esac
        cyc_end=$((t0 + cyc))
        # the last row's end: Linux's boot is still to come
        [ "$out" != end ] || [ "$cyc_end" -ge $(($(date +%s) + OK3572_BOOT_ALLOW)) ] || cyc_end=$(($(date +%s) + OK3572_BOOT_ALLOW))
        break
    done
    last=$k
    left=$((n - k - 1))

    # 5. the chain is over: Linux in the console from a new cycle, then ssh from a new boot
    until ok3572_chain_view; ok3572_con scan "$RD/console.ts" --back 2>/dev/null; do
        if [ "$(date +%s)" -gt "$cyc_end" ]; then meta cycle "no Linux in the console by the row's bound"; break; fi
        if ! kill -0 "$CAP" 2>/dev/null; then meta cycle "the helper ended before Linux was in the console"; break; fi
        sleep 2
    done
    meta t_linux "$(date +%s)"
    while :; do
        sleep 3
        boot1=$(timeout 8 ssh "${SSH_OPTS[@]}" -o ConnectTimeout=5 "$BOARD_HOST" 'cat /proc/sys/kernel/random/boot_id' 2>/dev/null)
        if [ -n "$boot1" ] && [ "$boot1" != "$BOOT0" ]; then break; fi
        if [ "$(date +%s)" -gt $((cyc_end + RETURN_BOUND)) ]; then rcc=5; break; fi
    done
    meta t_back "$(date +%s)"
    if [ "$rcc" = 5 ]; then
        [ -z "$boot1" ] || meta up "$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null)"
        meta rc_cycle 5
        meta needs_person "Linux did not answer from a new boot within $RETURN_BOUND s of the row's bound; the board needs a power cycle"
        clean="not done: Linux not back (${C_STAGED[*]} left on /userdata)"
        meta cleanup "$clean"
        note "NEEDS-PERSON: Linux did not answer from a new boot after row ${C_LAB[last]}: the OK3572-C needs a power cycle, through ok3572-c-kvm-power by the session that holds it, or at the carrier's power switch. Nothing more is sent. Do not retry. Left on /userdata: ${C_STAGED[*]}" >&2
    else
        meta back 1
        up=$(b 'cut -d. -f1 /proc/uptime' 2>/dev/null); [ -n "$up" ] && meta up "$up"
        kern1=$(b 'uname -r' 2>/dev/null)
        meta kernel_after "$kern1"
        [ "$kern1" = "$C_KERN0" ] || note "warning: the kernel after the chain is '$kern1', before it '$C_KERN0'" >&2
        if b "rm -f ${C_STAGED[*]} && ! ls $STAGE_DIR/once-*.bin >/dev/null 2>&1"; then
            clean="${C_STAGED[*]} removed (read back: no once-*.bin left)"
        else
            clean="NOT removed: ${C_STAGED[*]}"
            note "warning: the chain's stage was not removed: ${C_STAGED[*]}" >&2
        fi
        meta cleanup "$clean"
    fi
    stop_cap
    ok3572_chain_view
    ok3572_chain_close "$last"
    MMC_STAGED=
    RD=$CD
    meta cleanup "$clean"
    meta ended "$(date '+%F %T')"
    # the file mode's whole capture is here too: redacted as a run's
    redact_run "$CD"
    for k in $(seq 0 $((n - 1))); do
        if [ "$k" -gt "$last" ]; then printf '%s\tnot reached\t-\n' "${C_LAB[k]}" >> "$CD/chain.txt"; fi
    done
    note "chain: $((last + 1)) of $n row(s) ran, $left left; $CD/chain.txt"
    if [ "$rcc" = 5 ]; then exit 5; fi
    for k in $(seq 0 "$last"); do [ "${C_RC[k]}" = 0 ] || rc=4; done
    [ "$left" = 0 ] || rc=4
    exit "$rc"
}
