# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/verdict.sh - the verdict: the run's records and console read
# back into one verdict line, and the run's INDEX.txt. A part of
# tools/board.sh, sourced at its place there: its top-level lines run at that
# point of board.sh, with board.sh's variables and functions.

# plain CONSOLE: the console's lines without their stamp ("HH:MM:SS ", or the
# bridge capture's "<unix time> "), NULs and CRs
plain() { sed -E 's/^([0-9:]{8}|[0-9]{9,}\.[0-9]+) //' "$1" | tr -d '\0\r'; }

# deqp_stopped CONSOLE: dEQP ended the session itself: the console's last
# "deqp: done:" line (driver/samples/zephyr/deqp/src/main.cpp) says complete=0.
deqp_stopped() {
    local l
    [ -s "$1" ] || return 1
    # all of plain is read (no early exit: end_seen's note on pipefail)
    l=$(grep -a '^deqp: done: ' < <(plain "$1" 2>/dev/null) | tail -1)
    [ "${l##*, }" = complete=0 ]
}

# end_seen CONSOLE: the image's end is in the console: the board's end line, or
# a yk-record line whose class is a result (the board layer's last record).
end_seen() {
    local c=$1
    [ -s "$c" ] || return 1
    # grep reads plain through a process substitution, never a pipe: under
    # pipefail "plain | grep -q" failed whenever grep's early exit cut plain's
    # last write (SIGPIPE, or EPIPE where SIGPIPE is ignored), so a console
    # with the end line followed by more than a pipe's worth of lines read as
    # no end (Pi 4 rows E and NS of a27d69c0, 2026-10-10)
    # (and its stderr dropped: the writer cut short still says "Broken pipe",
    # which landed in front of the tally's verdict line)
    if [ -n "$END_RE" ] && grep -aqE "$END_RE" < <(plain "$c" 2>/dev/null); then return 0; fi
    if grep -aq 'yk-record: ' "$c"; then
        # (a FINGERPRINT, class fingerprint, is written beside the verdict, never as the end)
        case "$(ytools record --log "$c" --classify 2>/dev/null)" in
        verdict | ended_no_picture) return 0 ;;
        esac
    fi
    return 1
}

# legacy_result CONSOLE: the sample's own result line, until the board layer
# prints yk-record: on this board. Prints a label, or nothing.
legacy_result() {
    local c=$1 l st
    { [ -n "$LEGACY_RE" ] && [ -s "$c" ]; } || return 0
    l=$(plain "$c" | grep -aE "$LEGACY_RE" | tail -1)
    case "$l" in
    "") ;;
    # (a V3D image built before its closing record: the summary after its
    # INCOMPLETE record does not undo it)
    "deqp: summary: "*)
        if plain "$c" | grep -aqE '^v3d_deqp: build [^ ]+ INCOMPLETE[: ]'; then echo v3d_deqp_INCOMPLETE
        else echo deqp_summary; fi ;;
    "gl_test: all: "*) echo gl_test_all ;;
    *"RECORD end"*) echo gl_test_record_end ;;
    # a tree image (pi4 and pi5): the state word after the build id, not the line's last word
    "v3d_deqp: build "*)
        st=$(sed -nE 's/^v3d_deqp: build [^ ]+ (DONE|INCOMPLETE|STOPPED)[: ].*/\1/p' <<<"$l")
        echo "v3d_deqp_${st:-${l##* }}" ;;
    v3d_deqp:*) echo "v3d_deqp_${l##* }" ;;
    # the Pi 5 probes (only the pi5's LEGACY_RE has them): a label ending in
    # _fail is the verdict failed (verdict_line)
    "v3d_clear: PASS"*) echo v3d_clear_pass ;;
    "v3d_clear: FAIL"*) echo v3d_clear_fail ;;
    "v3d_triangle: PASS"*) echo v3d_triangle_pass ;;
    "v3d_triangle: FAIL"*) echo v3d_triangle_fail ;;
    "v3d_tfu: PASS"*) echo v3d_tfu_pass ;;
    "v3d_tfu: FAIL"*) echo v3d_tfu_fail ;;
    # rpi5_tex: two verdict lines, then its end line. A FAIL of either, or a
    # missing PASS line, is never a pass, whatever the end line says.
    "v3d_tex: FAIL"*) echo v3d_tex_fail ;;
    "v3d_cube: FAIL"*) echo v3d_cube_fail ;;
    "rpi5_tex: FAIL"*) echo rpi5_tex_fail ;;
    "rpi5_tex: done"*)
        if plain "$c" | grep -aq '^v3d_tex: FAIL'; then echo v3d_tex_fail
        elif plain "$c" | grep -aq '^v3d_cube: FAIL'; then echo v3d_cube_fail
        elif ! plain "$c" | grep -aq '^v3d_tex: PASS'; then echo v3d_tex_fail
        elif ! plain "$c" | grep -aq '^v3d_cube: PASS seamless=yes'; then echo v3d_cube_fail
        else echo rpi5_tex_pass; fi ;;
    "rpi5_hello: counted "*) echo rpi5_hello_counted ;;
    rpi5_dtb:\ done* | rpi5_ident:\ done*) echo "${l%%:*}_done" ;;
    rpi5_dtb:\ FAIL* | rpi5_ident:\ FAIL* | rpi5_mbox:\ FAIL* | rpi5_dispregs:\ FAIL* | rpi5_dlmap:\ FAIL* | rpi5_wdog:\ FAIL*) echo "${l%%:*}_fail" ;;
    rpi5_mbox:\ done*) echo rpi5_mbox_done ;;
    rpi5_dispregs:\ done*) echo rpi5_dispregs_done ;;
    rpi5_dlmap:\ done*) echo rpi5_dlmap_done ;;
    rpi5_scanout16:\ PASS* | rpi5_scanout32:\ PASS*) echo "${l%%:*}_pass" ;;
    rpi5_scanout16:\ FAIL* | rpi5_scanout32:\ FAIL*) echo "${l%%:*}_fail" ;;
    *) echo other ;;
    esac
}

# pvr_resets CONSOLE: the AM62P's GPU recoveries from the console, strongest
# source first (driver/rust/src/gpu/pvr/render.rs):
#  1. the run-end summary "render freelists: ... GPU recoveries N (HWR counter C)"
#     (grow_report: N = the counter now minus the counter when the render service
#     started, so N, not C, is this run's count);
#  2. else "render: HWR during fence F (counter A -> B)" lines, printed when a wait
#     sees the counter change (one line may cover several recoveries; the first A
#     is the counter at the service's start, hwr_seen): the last B minus the first A;
#  3. else 0, but only when the console shows the run reached its own end (the
#     sample's result line, legacy_result, or a result record); a run cut short is
#     absent, and so is one that ended in a fatal error or the RTI feeder's end
#     (END_RE matches those too, so end_seen is not this test).
pvr_resets() {
    local c=$1 n a0 b
    [ -s "$c" ] || { echo absent; return; }
    n=$(plain "$c" | sed -nE 's/.*render freelists: .*GPU recoveries ([0-9]+) \(HWR counter [0-9]+\).*/\1/p' | tail -1)
    if [ -n "$n" ]; then echo "$n"; return; fi
    a0=$(plain "$c" | sed -nE 's/.*render: HWR during fence [0-9]+ \(counter ([0-9]+) -> [0-9]+\).*/\1/p' 2>/dev/null | head -1)
    b=$(plain "$c" | sed -nE 's/.*render: HWR during fence [0-9]+ \(counter [0-9]+ -> ([0-9]+)\).*/\1/p' | tail -1)
    if [ -n "$b" ]; then echo $((b - a0)); return; fi
    if [ -n "$(legacy_result "$c")" ]; then echo 0; return; fi
    if grep -aq 'yk-record: ' "$c"; then
        case "$(ytools record --log "$c" --classify 2>/dev/null)" in
        verdict | ended_no_picture) echo 0; return ;;
        esac
    fi
    echo absent
}

# gl_test_set_verdict CONSOLE: the verdict of a run whose result is a legacy
# line: "failed" when the console's last "gl_test: all: F of T cases failed
# (P passed; X timed out ...)" (gl_test.c, the set or a list) has F or X above
# 0, else "done". Completion alone is not a pass: the i.MX8MP's CASE record of
# the same set reads failed (CASE_SET with passed < run), and one verdict rule holds on all
# three boards (2026-10-04; before it, a set with failures read done here).
gl_test_set_verdict() {
    local l f x
    l=$(plain "$1" 2>/dev/null | grep -aoE 'gl_test: all: -?[0-9]+ of [0-9]+ cases failed \([0-9]+ passed; [0-9]+ timed out' | tail -1)
    if [ -n "$l" ]; then
        f=$(sed -E 's/gl_test: all: (-?[0-9]+) of .*/\1/' <<<"$l")
        x=$(sed -E 's/.*passed; ([0-9]+) timed out/\1/' <<<"$l")
        if [ "$f" != 0 ] || [ "$x" != 0 ]; then echo failed; return; fi
    fi
    echo done
}

# single_case CONSOLE: "pass N" or "fail N" when the console is one gl_test case
# run alone, else nothing. gl_test_run prints "gl_test: start (case=N ...)":
# N >= 0 and not 7 is one case (7 is the regression set, -1 a list, whose
# per-case lines are not a run's verdict); its own "gl_test: case N <name>:
# PASS|FAIL|TIMEOUT" line (gl_test.c run_case) is the result. Such a run prints
# no "gl_test: all:" line, so without this it read as no result even when the
# case passed (AM62P gl_test case 176, 2026-10-04).
# The line can occur more than once: v3d_gl_test's frozen record (Pi 4,
# "v3d_gl_test RECORD" ... "RECORD end") replays the run's last 22 log lines
# after the live run. Every occurrence is read, with the set verdict's rule
# (gl_test_set_verdict): any FAIL or TIMEOUT is "fail", "pass" only when every
# occurrence is PASS. The replay ring holds 22 lines, so a long case's early
# lines can be missing from it; the live copy is still read.
single_case() {
    local c=$1 n l
    [ -s "$c" ] || return 0
    n=$(plain "$c" | sed -nE 's/.*gl_test: start \(case=([0-9]+) .*/\1/p' | tail -1)
    { [ -n "$n" ] && [ "$n" != 7 ]; } || return 0
    l=$(plain "$c" | grep -aoE "gl_test: case $n [^:]*: (PASS|FAIL|TIMEOUT)")
    [ -n "$l" ] || return 0
    if grep -qE ': (FAIL|TIMEOUT)$' <<<"$l"; then
        echo "fail $n"
    else
        echo "pass $n"
    fi
}

# verdict_line DIR: the verdict of a run, from its files alone (run and tally
# both call it). Sets V_LINE, V_RC, V_VERDICT, V_SCAN, and V_WHY (a refusal's
# message, else empty).
verdict_line() {
    local dir=$1 name boot probe rcc bv="" verdict="" result=none resets=absent rec="" shown="" rec0 line cls kname unsup="" status t6p route cstop
    local console=$dir/console.txt scan="" lost=0 tftp=none tl up="" ba=? recf=absent sc ring=""
    # a capture whose console.txt was never derived (an imported bridge log)
    [ -f "$console" ] || [ ! -f "$dir/console.ts" ] || console=$dir/console.ts
    name=$(mget name "$dir"); boot=$(mget boot "$dir"); probe=$(mget probe "$dir"); rcc=$(mget rc_cycle "$dir")
    # shellcheck disable=SC2046  # the words of the cleared record
    rec0=$(rec_args $(mget rec0 "$dir"))
    # a refusal (run_refused) is read before the backend's files: the board was
    # not rebooted, so no back=1 is not "the board did not come back"
    route=$boot
    V_WHY=
    if [ -n "$(mget refused_rc "$dir")" ] && [ -z "$(mget t_reboot "$dir")" ]; then
        route=refused
        V_WHY=$(mget refused "$dir")
    fi
    case "$route" in
    refused) bv=refused; verdict=refused; rcc=$(mget refused_rc "$dir") ;;
    tryboot)
        if [ "$(mget back "$dir")" != 1 ]; then bv=not_back; rcc=${rcc:-5}
        # the pi5's console file wait ended at RUN_BOUND after the image's first
        # end line but before its last (console_file_wait): the console is cut
        # off, whatever its first end line says, and never a pass
        elif [ "$BOARD" = pi5 ] && [[ $(mget console_file_end "$dir") == "timeout: the image's last line"* ]]; then bv=cut_off
        elif end_seen "$console"; then bv=complete
        else bv=no_end_line; fi
        ;;
    uboot-tftp | uboot-mmc)
        if [ "$BOARD" = am62p ] && [ "$(mget console_source "$dir")" = ramlog ]; then
            # the ring console (AM62P_IMAGE_CONSOLE=ramlog): no phase scan, the
            # boot from a new boot_id and a whole ring, then the image's end
            ring=$(mget ramlog "$dir")
            if [ "$rcc" = 5 ]; then
                if [ "$(mget boot_id_changed "$dir")" = no ]; then bv=same_boot; else bv=no_answer; fi
            elif [ "$(mget boot_id_changed "$dir")" != yes ]; then bv=same_boot; rcc=${rcc:-5}
            elif [ "$ring" != ok ]; then bv=ring_${ring%%:*}
            elif end_seen "$console"; then bv=complete
            else bv=no_end_line; fi
        elif [ "$BOARD" = am62p ]; then
            # the AM62P phase scan: tools/am62p_netboot_uart.py stays the one reader
            scan=$(python3 "$HERE/am62p_netboot_uart.py" scan "$dir/console.ts" --token "$(mget token "$dir")" 2>/dev/null)
            bv=$(sed -n 's/.*verdict=\([a-z_]*\).*/\1/p' <<<"$scan")
            bv=${bv:-scan_failed}
            if [ "$probe" = 1 ]; then
                # the probe passes on the failure path, and only with the evidence
                # that each stage it exists to prove was reached: TFTP, the DHCP
                # lease and the server's refusal; eMMC, U-Boot's own line that
                # its ext4load of the absent file failed (the scan's load_failed)
                if [ "$boot" = uboot-mmc ]; then
                    if [ -z "$rcc" ] && [ "$bv" = load_failed ]; then verdict=probe_ok; else verdict=probe_failed; fi
                elif [ -z "$rcc" ] && [ "$bv" = fetch_failed ] && grep -aq 'DHCP client bound' "$dir/console.ts" &&
                    grep -aq 'File not found' "$dir/console.ts"; then verdict=probe_ok; else verdict=probe_failed; fi
            fi
        elif [ "$BOARD" = imx95 ] && [ "$boot" = uboot-mmc ] &&
            { [ "$(mget route "$dir")" = typed ] || [ "$(mget console_capture "$dir")" = file ]; }; then
            # the typed one-shot, or the hook's with the console file:
            # tools/imx95_uboot_console.py's scan of the console is the boot
            # verdict (a glmark2 image: its score line must be there too, the
            # run's end_re); the record is bbm.txt, else the console's
            # yk-record: lines
            imx95_scan "$dir"
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                # no image staged: U-Boot's load line refuses the missing file and
                # boots Linux; the record untouched
                if [ -z "$rcc" ] && [ "$bv" = refused ] && [ "$IMX95_BACK" = 1 ] &&
                    { [ -z "$rec" ] || [ "$rec" = "$rec0" ]; }; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            fi
        elif [ "$BOARD" = ok3572-c ]; then
            # the typed one-shot: tools/ok3572_uboot_console.py's scan of the
            # console is the boot verdict. The image prints no record, so a
            # scan that says done (go, the marker, the image's own PSCI end
            # line, Linux from a new cycle) is the run's verdict; with
            # OK3572_EXPECT=watchdog the run is done only when WDT0 ended it
            ok3572_scan "$dir"
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$(mget reads "$dir")" = 1 ]; then
                # U-Boot's prompt reads: every read answered and reset typed
                # (the helper's uboot-reads.txt), and Linux from a new cycle
                if [ -z "$rcc" ] && [ "$OK3572_BACK" = 1 ] &&
                    grep -qx 'ok3572-reads: verdict=answered reset=typed' "$dir/uboot-reads.txt" 2>/dev/null; then
                    bv=reads_ok
                else bv=reads_failed; fi
                verdict=$bv
            elif [ "$probe" = 1 ]; then
                if [ -z "$rcc" ] && [ "$bv" = refused ] && [ "$OK3572_BACK" = 1 ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            elif [ "$(mget expect "$dir")" = watchdog ]; then
                if [ "$bv" = watchdog_reset ] && [[ $scan == *,armed,* ]]; then
                    verdict=done; result=console:watchdog_reset
                elif [ "$bv" = done ]; then verdict=failed; result=console:image_end
                fi
            elif [ "$bv" = done ] && ! grep -aq 'yk-record: ' "$console" 2>/dev/null; then
                verdict=done; result=console:image_end
            fi
        elif [ "$boot" = uboot-mmc ]; then
            # no console and no server log: the board came back from a new boot
            # with the one-shot cleared (rc_cycle 6 otherwise), and the record
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                if [ -z "$rcc" ] && [ "$rec" = "$rec0" ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            else bv=cycled; fi
        else
            tl=$(cat "$dir/tftp.txt" 2>/dev/null)
            if grep -q " done " <<<"$tl"; then
                tftp="done:$(sed -n 's/.* done .* bytes=\([0-9]*\) .*seconds=\([0-9.]*\).*/\1B\/\2s/p' <<<"$tl" | head -1)"
            elif grep -q " refused .*cause=not_found" <<<"$tl"; then tftp=not_found
            elif [ -n "$tl" ]; then tftp=failed; fi
            rec=$(rec_file "$dir"); shown=$rec
            up=$(mget up "$dir")
            if [ "$rcc" = 5 ]; then
                if [ -n "$up" ]; then bv=no_reboot; else bv=no_answer; fi
            elif [ "$probe" = 1 ]; then
                if [ "$tftp" = not_found ] && [ "$rec" = "$rec0" ]; then bv=probe_ok; else bv=probe_failed; fi
                verdict=$bv
            elif [ "$tftp" = none ]; then bv=no_request
            elif [ "${tftp%%:*}" != done ]; then bv=fetch_failed
            else bv=fetched; fi
        fi
        ;;
    kexec-dev)
        if [ "$(mget jump "$dir")" = failed ]; then bv=no_jump; rcc=${rcc:-5}
        elif [ "$(mget back "$dir")" != 1 ]; then bv=not_back; rcc=${rcc:-5}
        elif [ -n "$REC_SINK" ]; then
            if [ -z "$(mget lost "$dir")" ]; then bv=no_jump; else bv=complete; fi
            rec=$(rec_file "$dir"); shown=$rec
        # a fatal error is never done, summary or not; the RTI feeder's end
        # (the image outlived its bounded feeding) only counts without a result
        elif grep -aq 'ZEPHYR FATAL ERROR' < <(plain "$console" 2>/dev/null); then bv=fatal
        elif [ -n "$(legacy_result "$console")" ] || [ -n "$(single_case "$console")" ]; then bv=complete
        # a NanoPC-T6 probe: its own verdict judges the lines, those it stopped before too
        elif [ -n "$(t6_probe "$console")" ]; then bv=complete
        elif grep -aq 'RTI feeder lifetime over' < <(plain "$console" 2>/dev/null); then bv=watchdog_end
        elif end_seen "$console"; then bv=complete
        else bv=no_end_line; fi
        ;;
    *) bv=unknown_boot ;;
    esac
    # the result: a record (SNVS, or the console's yk-record: lines), else the
    # sample's own result line
    if [ -z "$verdict" ]; then
        case "$bv" in
        complete | done | fetched | cycled)
            if [ -n "$rec" ] && [ "$rec" = "$rec0" ]; then rec=""; fi
            if [ -z "$rec" ] && [ -s "$console" ] && grep -aq 'yk-record: ' "$console"; then
                rec=$(ytools record --log "$console" | sed -n 's/^verdict record: //p')
                shown=$rec
            fi
            if [ -n "$rec" ]; then
                # shellcheck disable=SC2086  # four words, three on the X2
                line=$(yrec --line $rec) || line=
                cls=$(sed -n 's/^class=\([^ ]*\).*/\1/p' <<<"$line")
                kname=$(sed -n 's/.* name=\([^ ]*\).*/\1/p' <<<"$line")
                resets=$(sed -n 's/.* resets=\([^ ]*\).*/\1/p' <<<"$line")
                resets=${resets:-absent}
                unsup=$(sed -n 's/.* unsupported=\([^ ]*\).*/\1/p' <<<"$line")
                result="record:$kname"
                status=$(sed -n 's/.* status=\([^ ]*\).*/\1/p' <<<"$line")
                case "$cls" in
                verdict)
                    # the record's own pass/fail (record --line status=):
                    # done only for a pass or a kind without one (n/a)
                    case "$status" in
                    pass | n/a) verdict=done ;;
                    fail) verdict=failed ;;
                    *) verdict=bad_record ;; # invalid, or no status word
                    esac
                    ;;
                died_after=* | ended_no_picture) verdict=$cls ;;
                fingerprint) verdict=no_record ;; # a checksum beside a verdict, never one (record.rs)
                no_magic) verdict=bad_record ;;
                *) verdict=classify_failed ;;
                esac
            elif [ "$BOARD" = imx8mp ] || [ "$BOARD" = imx95 ]; then
                verdict=no_record
            else
                sc=$(single_case "$console")
                t6p=$(t6_probe "$console")
                if [ -n "$sc" ]; then
                    # one gl_test case run alone: its own line is the verdict
                    result=legacy:gl_test_case
                    if [ "${sc%% *}" = pass ]; then verdict=done; else verdict=failed; fi
                elif [ -n "$t6p" ]; then
                    # a NanoPC-T6 probe: t6-verdict.sh's PASS or FAIL
                    result="legacy:t6-verdict_${t6p#* }"
                    if [ "${t6p%% *}" = pass ]; then verdict=done; else verdict=failed; fi
                else
                    result=$(legacy_result "$console")
                    if [ -n "$result" ]; then
                        # a probe's own FAIL line (pi5); every other label: the set's rule
                        case "$result" in
                        *_fail) verdict=failed ;;
                        # a dEQP tree image (pi4, pi5) ends on 'v3d_deqp: build B
                        # DONE|STOPPED|INCOMPLETE END ...': only DONE is a finished tree
                        v3d_deqp_INCOMPLETE | v3d_deqp_STOPPED) verdict=failed ;;
                        *) verdict=$(gl_test_set_verdict "$console") ;;
                        esac
                        result="legacy:$result"
                    else verdict=no_record; result=none; fi
                fi
            fi
            ;;
        *) verdict=$bv ;;
        esac
    fi
    # the GPU reset count: the record's, else the board's console line
    if [ "$resets" = absent ] && [ -n "$RESET_RE" ] && [ -f "$console" ]; then
        resets=$(grep -acF "$RESET_RE" "$console")
    fi
    if [ "$resets" = absent ] && [ "$BOARD" = am62p ] && [ -f "$console" ]; then
        resets=$(pvr_resets "$console")
    fi
    # x2: the console's GC7000UL recoveries, or unread without a console that
    # covers the run (x2_resets); an x2 line never says absent
    if [ "$resets" = absent ] && [ "$BOARD" = x2 ]; then
        resets=$(x2_resets "$console")
    fi
    # first of the three "done, but": the line still carries resets= and lost=
    if [ "$verdict" = done ] && deqp_stopped "$console"; then verdict=done_stopped; fi
    case $resets in
    '' | *[!0-9]*) ;; # absent, unread: no count to compare
    *) if [ "$verdict" = done ] && [ "$resets" -gt 0 ]; then verdict=done_with_resets; fi ;;
    esac
    # cases the image counted as run whose lines the console capture lost (a serial bridge
    # that stalls drops its backlog): the image's counters against the result lines seen
    # (deqp-uart-tally.py --lost). done only means complete when the capture is.
    if [ -s "$console" ] && grep -aq 'deqp: summary: ' "$console"; then
        lost=$(python3 "$HERE/cts/deqp-uart-tally.py" --lost "$console" 2>/dev/null) || lost=
        if [ "${lost:-0}" -gt 0 ] 2>/dev/null && [ "$verdict" = done ]; then verdict=done_lossy; fi
    fi
    if [ -n "$rcc" ]; then V_RC=$rcc
    elif [ "$verdict" = done ] || [ "$verdict" = probe_ok ] || [ "$verdict" = reads_ok ]; then V_RC=0
    else V_RC=4; fi
    if [ -n "$(mget t_back "$dir")" ] && [ -n "$(mget t_reboot "$dir")" ]; then
        ba=$(($(mget t_back "$dir") - $(mget t_reboot "$dir")))
    fi
    [ -n "$shown" ] && recf=${shown// /,}
    V_VERDICT=$verdict
    V_LINE="board.sh $BOARD $name rc=$V_RC verdict=$verdict boot=$boot $ROW boot_verdict=$bv result=$result resets=$resets record=$recf back_after=${ba}s"
    # the am62p ring console: the line names the console's source
    if [ -n "$ring" ]; then V_LINE+=" console=ramlog ramlog=${ring// /_}"; fi
    # the reTerminal's line says where it was measured (a CM4, not the Pi 4)
    if [ "$BOARD" = reterminal ]; then V_LINE+=" measured_on=reTerminal(CM4)"; fi
    # what the run could not measure, its own outcome beside the verdict (kind GLMARK2)
    if [ -n "${unsup:-}" ] && [ "$unsup" != absent ]; then V_LINE+=" unsupported=$unsup"; fi
    if [ "${lost:-0}" -gt 0 ] 2>/dev/null; then V_LINE+=" lost=$lost"; fi
    # X2_STOP_APPS / X2_STOP_CONTAINERS: the containers this run stopped
    if [ "$BOARD" = x2 ]; then
        cstop=$(mget apps_stopped "$dir")
        if [ -n "$cstop" ]; then V_LINE+=" containers_stopped=${cstop// /,}"; fi
    fi
    case "$BOARD:$boot" in
    imx8mp:uboot-tftp | imx95:uboot-tftp) V_LINE+=" tftp=$tftp uptime=${up:-?}s" ;;
    imx8mp:uboot-mmc | imx95:uboot-mmc | ok3572-c:uboot-mmc) V_LINE+=" uptime=${up:-?}s" ;;
    x2:uboot-mmc) V_LINE+=" uptime=${up:-?}s" ;;
    esac
    if [ "$ROW" = DEV ]; then V_LINE+=" (kexec-dev: a development run, never a row)"; fi
    V_SCAN=$scan
    return 0
}

# write_index DIR: INDEX.txt (records/README.md): the run, the verdict line,
# the decoded records, and every file with its sha256 and line count.
write_index() {
    local dir=$1 f rec kind
    if [ "$ROW" = DEV ]; then kind="DEV: a development run, never a row"; else kind="a row"; fi
    {
        echo "# tools/board.sh run record (driver/docs/one-method.md section 4; records/README.md)"
        echo "runner: tools/board.sh build ${BOARD_BUILD_ID:=$(build_describe)}"
        echo "board: $BOARD${BOARD_MEASURED:+ (measured on the $BOARD_MEASURED)}"
        echo "boot: $(mget boot "$dir") ($kind)"
        echo "name: $(mget name "$dir")"
        echo "image: $(mget image "$dir") sha256 $(mget image_sha256 "$dir") size $(mget image_size "$dir") footprint $(mget footprint "$dir")"
        echo "image build: $(mget image_build "$dir")"
        echo "image zephyr: $(mget image_zephyr "$dir")"
        local con=$dir/console.txt
        [ -f "$con" ] || [ ! -f "$dir/console.ts" ] || con=$dir/console.ts
        echo "build line printed at boot: $(boot_build "$con")"
        echo "started: $(mget started "$dir")"
        echo "ended: $(mget ended "$dir")"
        echo "verdict: $V_LINE"
        [ -n "$V_SCAN" ] && echo "phase scan: $V_SCAN"
        echo "records:"
        rec=$(rec_file "$dir")
        if [ -n "$rec" ]; then
            # shellcheck disable=SC2086  # four words, three on the X2
            yrec $rec 2>&1 | sed 's/^/  /'
        elif [ -s "$dir/console.txt" ] && grep -aq 'yk-record: ' "$dir/console.txt"; then
            ytools record --log "$dir/console.txt" 2>&1 | sed 's/^/  /'
        elif [ "$REC_SINK" = bbm ]; then
            echo "  none (no BBM record was read)"
        elif [ -n "$REC_SINK" ]; then
            echo "  none (no SNVS record was read)"
        else
            echo "  none (the console has no yk-record line: the image prints none)"
        fi
        echo "files (sha256, lines):"
        for f in "$dir"/*; do
            { [ -f "$f" ] && [ "${f##*/}" != INDEX.txt ]; } || continue
            printf '%s  %s  %s\n' "$(sha256sum "$f" | cut -d' ' -f1)" "$(wc -l < "$f")" "${f##*/}"
        done
    } > "$dir/INDEX.txt"
}

# finish: redact, compute the verdict from the files, write INDEX.txt, print
# the line, exit with its code.
finish() {
    meta ended "$(date '+%F %T')"
    redact_run "$RD"
    verdict_line "$RD"
    write_index "$RD"
    # what the record says (the summary lines the old tryboot runner printed; every console board)
    if [ -s "$RD/console.txt" ]; then
        plain "$RD/console.txt" | grep -aE 'Booting Zephyr|: build [0-9a-f]|deqp: (done|summary|fatal)|cases passed|recoveries: |GPU reset \(recovery|RECORD end|DONE|INCOMPLETE|STOPPED|gl_test: all: |yk-record: |ZEPHYR FATAL|RTI feeder lifetime over|: PSCI SYSTEM_RESET at ' |
            sed 's/^/  /'
    fi
    sed -n '/^records:/,/^files/p' "$RD/INDEX.txt" | sed '$d'
    echo "$V_LINE"
    note "record $RD/INDEX.txt"
    exit "$V_RC"
}

CAP=
stop_cap() { if [ -n "${CAP:-}" ]; then kill "$CAP" 2>/dev/null; wait "$CAP" 2>/dev/null; CAP=; fi; }
