# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/lib/tree.sh - tree, gm and gm-lines, tally and diff: a table of
# images run one after the other, and the reads of run directories. A part of
# tools/board.sh, sourced at its place there: its top-level lines run at that
# point of board.sh, with board.sh's variables and functions.

# ---- tree ----------------------------------------------------------------------------
# tree_rows TABLE: "name<TAB>image<TAB>selector<TAB>filter" per row, in order
tree_rows() {
    local table=$1
    if [ -n "${TREE_IMAGE:-}" ]; then
        # imx8mn: the selector through boot.scr's counted table (tools/board/imx8mn.sh, imx8mn_tree)
        case "$BOARD" in imx8mp | x2 | imx8mn) ;; *) die "TREE_IMAGE (one image, the row picked by the selector) needs a board with a selector: imx8mp, x2, imx8mn" 2 ;; esac
        awk -v img="$TREE_IMAGE" '/^[[:space:]]*(#|$)/ { next } { printf "e%02d\t%s\t%d\t%s\n", n, img, n, $0; n++ }' "$table"
    elif [ -n "${TREE_IMAGE_DIR:-}" ]; then
        awk -v dir="$TREE_IMAGE_DIR" -v tag="${TREE_TAG:-}" '
            /^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); next }
            /^[[:space:]]*(#|$)/ { next }
            { n++; lab = (l != "") ? l : "img" n "-" tag; l = ""
              printf "%s\t%s/%s/zephyr/zephyr.bin\t-\t%s\n", lab, dir, lab, $0 }' "$table"
    else
        awk '/^[[:space:]]*(#|$)/ { next } { printf "%s\t%s\t%s\t-\n", $1, $2, ($3 == "" ? "-" : $3) }' "$table"
    fi
}

in_rows() { # in_rows INDEX SPEC: SPEC like 3,5-9 (empty: every row)
    local i=$1 spec=${2:-} part a b parts=()
    [ -z "$spec" ] && return 0
    IFS=, read -ra parts <<<"$spec"
    for part in "${parts[@]}"; do
        a=${part%-*}; b=${part#*-}
        [ "$i" -ge "$a" ] && [ "$i" -le "$b" ] && return 0
    done
    return 1
}

# finished_run OUTDIR NAME IMAGE: the directory of NAME's finished run of IMAGE
finished_run() {
    local out=$1 name=$2 img=$3 sha8="" d
    [ -f "$img" ] && sha8=$(sha256sum "$img" | cut -c1-8)
    for d in "$out"/*/; do
        is_run_of "$name" "$d" "$sha8" && [ -f "$d/INDEX.txt" ] && { echo "${d%/}"; return 0; }
    done
    return 1
}

# builder_ok TREE_IMAGE_DIR LABEL N: wait for a builder's verdict on the image
# (pi4-deqp-images.sh's <label>.built, am62p-deqp-images.sh's build.out); 0 = built
builder_ok() {
    local dir=$1 lab=$2 n=$3 rc
    if compgen -G "$dir/*.built" > /dev/null; then
        while [ ! -s "$dir/$lab.built" ]; do sleep 10; done
        read -r _ rc _ < "$dir/$lab.built"
        [ "$rc" = rc=0 ] || { note "$lab: not built ($rc), skipped: see $dir/$lab.log"; return 1; }
    elif [ -f "$dir/build.out" ]; then
        until grep -q "^img$n rc=" "$dir/build.out"; do sleep 20; done
        grep -q "^img$n rc=0 " "$dir/build.out" || { note "img$n build failed: skipped"; return 1; }
    fi
    return 0
}

# tree_run_one NAME IMAGE SEL OUTDIR: one run of the chain, with the retry rule
tree_run_one() {
    local name=$1 img=$2 sel=$3 out=$4 r tries=0 d
    local retries=${TREE_RETRIES:-$TREE_RETRIES_DEFAULT} wait=${TREE_RETRY_S:-30}
    if [ "$DRY" = 0 ] && d=$(finished_run "$out" "$name" "$img"); then
        note "$name: finished run $d, skipped"
        return 0
    fi
    while :; do
        echo "=== $name ($(basename "$img")${sel:+, selector $sel}) $(date '+%F %T')"
        if [ "$sel" != - ]; then
            SEL=$sel "$SELF" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$BOARD" run "$img" "$out" "$name" < /dev/null
        else
            env -u SEL "$SELF" "${DRYFLAG[@]+"${DRYFLAG[@]}"}" "$BOARD" run "$img" "$out" "$name" < /dev/null
        fi
        r=$?
        echo "=== $name rc=$r $(date '+%F %T')"
        case "$r" in
        3)
            # a dry run shows the whole table; it never waits
            [ "$DRY" = 1 ] && return 0
            tries=$((tries + 1))
            [ "$tries" -le "$retries" ] || { note "$name refused; the chain stops"; exit 3; }
            note "$name refused (try $tries of $retries); again in $wait s"
            sleep "$wait"
            ;;
        5) note "$name: the board did not come back; the chain stops (never keep booting)"; exit 5 ;;
        *) return 0 ;;
        esac
    done
}

# name_pages NAME IMAGE SEL OUTDIR: the selector form's DEQP_FAILS pages for a
# row with a failure, another status or a case without a result (six names
# per boot, four on the X2; pages until per * (page + 1) >= the row's tally of
# fail + other + no-result, not a fixed page count and not the saturated w0 low byte)
name_pages() {
    local name=$1 img=$2 sel=$3 out=$4 d words t tp tf tn to tb nr page per
    d=$(finished_run "$out" "$name" "$img") || return 0
    words=$(rec_file "$d")
    [ -n "$words" ] || return 0
    # shellcheck disable=SC2086  # four words, three on the X2
    t=$(yrec --line $words | sed -n 's/.* tally=//p')
    { [ -n "$t" ] && [ "$t" != - ]; } || return 0
    IFS=, read -r tp tf tn to tb <<<"$t"
    nr=$((tb - tp - tf - tn - to))
    [ $((tf + to + nr)) -gt 0 ] || return 0
    page=-1
    while :; do
        page=$((page + 1))
        tree_run_one "$name-p$page" "$img" $((0x8000 | page << 8 | sel)) "$out"
        d=$(finished_run "$out" "$name-p$page" "$img") || break
        words=$(rec_file "$d")
        [ -n "$words" ] && [ $(((0x${words%% *} >> 8) & 255)) = 10 ] || break
        # a page holds two names a word after w0: six, or four on the X2 (no w3;
        # rec_file drops the stand-in of an older X2 page file)
        # shellcheck disable=SC2086
        set -- $words; per=$((($# - 1) * 2))
        [ $((per * (page + 1))) -ge $((tf + to + nr)) ] && break
    done
}

cmd_tree() {
    # the DK's tree is its default backend's, a sweep and not a table of images
    # (hook_stm32mp257f_dk_early); only the typed routes come here
    if [ "$BOARD" = stm32mp257f-dk ]; then
        die "no tree with BOARD_BOOT=$BOOT: the STM32MP257F-DK's dEQP-GLES2 tree is the default backend's, BOARD_BOOT=uboot-sd tools/board.sh stm32mp257f-dk tree [sweep options] <zephyr.bin> <outdir>" 2
    fi
    [ $# -eq 2 ] || usage
    local table=$1 out=$2 i=0 name img sel filt rows
    [ -f "$table" ] || die "no table $table" 2
    rows=$(tree_rows "$table") || exit $?
    [ -n "$rows" ] || die "the table $table has no rows" 2
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ mkdir -p $out; write $out/tree.txt ($(grep -c . <<<"$rows") rows)"
    else
        mkdir -p "$out" || die "cannot create $out"
        printf '%s\n' "$rows" > "$out/tree.txt"
    fi
    note "tree: $(grep -c . <<<"$rows") rows from $table, build ${BOARD_BUILD_ID:=$(build_describe)}"
    while IFS=$'\t' read -r name img sel filt; do
        if in_rows "$i" "${TREE_ROWS:-}"; then
            if [ -n "${TREE_IMAGE_DIR:-}" ] && [ "$DRY" = 0 ] && ! builder_ok "$TREE_IMAGE_DIR" "$name" $((i + 1)); then
                i=$((i + 1))
                continue
            fi
            tree_run_one "$name" "$img" "$sel" "$out"
            if [ "$sel" != - ] && [ "${NAMES:-1}" != 0 ] && [ "$DRY" = 0 ]; then name_pages "$name" "$img" "$sel" "$out"; fi
        fi
        i=$((i + 1))
    done <<<"$rows"
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ tools/board.sh $BOARD tally $out${TREE_PREV:+; tools/board.sh $BOARD diff $TREE_PREV $out}"
        exit 0
    fi
    "$SELF" "$BOARD" tally "$out"
    [ -n "${TREE_PREV:-}" ] && "$SELF" "$BOARD" diff "$TREE_PREV" "$out"
    echo TREE-EXIT
}

# ---- glmark2 pages (i.MX8MP) ------------------------------------------------------------
# gm_const NAME: YK_RECORD_<NAME> of the generated record header (record.rs), so the
# selector family is defined once
gm_const() {
    local v
    v=$(sed -n "s/^#define YK_RECORD_$1 \(0x[0-9a-f]*\)u\$/\1/p" "$REPO/driver/zephyr/lib/board/include/yakogl_record.h")
    [ -n "$v" ] || die "YK_RECORD_$1 is not in yakogl_record.h" 2
    echo $((v))
}

cmd_gm() {
    [ $# -eq 3 ] || usage
    [ "$BOARD" = imx8mp ] || die "gm: the pages are for a board without a console (imx8mp); $BOARD prints the lines itself" 2
    local img=$1 out=$2 what=$3 n sel base tsh f_pages t_f t_p0 t_p1
    base=$(gm_const GM_SEL) && tsh=$(gm_const GM_SEL_T_SHIFT) && f_pages=$(gm_const GM_F_PAGES) &&
        t_f=$(gm_const GM_SEL_F) && t_p0=$(gm_const GM_SEL_P0) && t_p1=$(gm_const GM_SEL_P1) || exit 2
    case "$what" in fps | pictures) ;; *) usage ;; esac
    [ -f "$img" ] || [ "$DRY" = 1 ] || die "no image $img" 2
    if [ "$DRY" = 1 ]; then echo "DRY host\$ mkdir -p $out"; else mkdir -p "$out" || die "cannot create $out"; fi
    case "$what" in
    fps)
        for n in $(seq 0 $((f_pages - 1))); do
            in_rows "$n" "${GM_ROWS:-}" || continue
            tree_run_one "$(printf 'gm-f%02d' "$n")" "$img" $((base | t_f << tsh | n)) "$out"
        done
        ;;
    pictures)
        # the 33 scenes of the default list (record.rs GLMARK2_DEFAULT_LIST)
        for n in $(seq 0 32); do
            in_rows "$n" "${GM_ROWS:-}" || continue
            for sel in "a $t_p0" "b $t_p1"; do
                tree_run_one "$(printf 'gm-p%02d%s' "$n" "${sel% *}")" "$img" $((base | ${sel#* } << tsh | n)) "$out"
            done
        done
        ;;
    esac
    if [ "$DRY" = 1 ]; then
        echo "DRY host\$ tools/board.sh $BOARD gm-lines $out"
        exit 0
    fi
    "$SELF" "$BOARD" gm-lines "$out"
}

# gm_run_dirs DIR: the page runs of DIR (gm-f<NN>, gm-p<NN>a|b, cl-rate) that kept a
# record, in name order (time first: a page run again comes later)
gm_run_dirs() {
    local d base
    for d in "$1"/*/; do
        base=${d%/}
        base=${base##*/}
        [[ $base =~ ^[0-9]{8}-[0-9]{4}-(gm-f[0-9]{2}|gm-p[0-9]{2}[ab]|cl-rate)-[0-9a-f]{8}$ ]] || continue
        [ "$(wc -w < "$d/snvs.txt" 2>/dev/null)" = 4 ] && echo "${d%/}"
    done
}

cmd_gm_lines() {
    [ $# -eq 1 ] || usage
    local out=$1 d words=() runs=()
    [ -d "$out" ] || die "no directory $out" 2
    mapfile -t runs < <(gm_run_dirs "$out")
    [ ${#runs[@]} -gt 0 ] || die "no GM page run with a record in $out (gm-f*, gm-p*, cl-rate with snvs.txt)" 2
    for d in "${runs[@]}"; do
        # shellcheck disable=SC2207  # four hex words
        words+=($(cat "$d/snvs.txt"))
    done
    ytools record glmark2-pages "${words[@]}" > "$out/glmark2-pages.txt" || die "cannot decode the records of $out"
    cat "$out/glmark2-pages.txt"
    note "gm-lines: ${#runs[@]} runs decoded into $out/glmark2-pages.txt"
}

# ---- tally / diff -----------------------------------------------------------------------
# run_dirs DIR: the run directories of a tree, in the tree's order (tree.txt,
# each row followed by its DEQP_FAILS pages), else in name order
run_dirs() {
    local dir=$1 name d
    if [ -f "$dir/tree.txt" ]; then
        while IFS=$'\t' read -r name _; do
            for d in "$dir"/*/; do is_run_of "$name" "$d" && [ -f "$d/meta.txt" ] && echo "${d%/}"; done
            for d in "$dir"/*/; do
                [[ ${d%/} =~ -$name-p[0-9]+-([0-9a-f]{8}|probe)$ ]] && [ -f "$d/meta.txt" ] && echo "${d%/}"
            done
        done < "$dir/tree.txt"
    else
        for d in "$dir"/*/; do [ -f "$d/meta.txt" ] && echo "${d%/}"; done
    fi
}

# py_list A B ...: Python's repr of a list of strings, as the old i.MX8MP tree runner printed them
py_list() { local s="" x; for x in "$@"; do s+="${s:+, }'$x'"; done; echo "[$s]"; }

# results_tsv DIR: the selector form's per-row results, as the old i.MX8MP tree runner
# wrote them (results.tsv, rows.md, the TALLY line): begun passed failed notsup
# other noresult and the failing names; '-' is absent, never 0
results_tsv() {
    local dir=$1 name img sel filt d words t tp tf tn to tb nr page last per need c w p f n inside joined line derived fs=() names=() ws=()
    printf '# index\tfilter\tbegun\tpassed\tfailed\tnotsup\tother\tnoresult\tfailing names (%s-separated)\n' "';'" > "$dir/results.tsv"
    while IFS=$'\t' read -r name img sel filt; do
        d=$(finished_run "$dir" "$name" "$img") || d=
        words=
        [ -n "$d" ] && words=$(rec_file "$d")
        t=
        derived=0
        # shellcheck disable=SC2086  # four words, three on the X2
        if [ -n "$words" ]; then
            line=$(yrec --line $words)
            t=$(sed -n 's/.* tally=//p' <<<"$line")
            # a three-word DEQP record has no begun count (w3): it is the sum, and no case is
            # known to have begun without a result
            [[ $line == *" begun=derived "* ]] && derived=1
        fi
        if [ -z "$t" ] || [ "$t" = - ]; then
            echo "$name: no usable record ${words:-absent}"
            printf '%s\t%s\t-\t-\t-\t-\t-\t-\t-\n' "$sel" "$filt" >> "$dir/results.tsv"
            continue
        fi
        IFS=, read -r tp tf tn to tb <<<"$t"
        nr=$((tb - tp - tf - tn - to))
        if [ "$derived" = 1 ]; then nr=-; fi
        names=()
        IFS=, read -ra fs <<<"$filt"
        # the row's pages: ceil(need / per) with need the entry's tally of fail + other
        # + no-result (every case that is neither Pass nor NotSupported; the w0 low
        # byte saturates at 255 and is not read) and per the names a page holds (six,
        # four on the X2, from page 0's word count); a page below that count that did
        # not finish is PAGE<n>-ABSENT. No page 0: the names were not read (NAMES=0, or
        # the row's page boots did not run)
        need=$((tf + to + ${nr/#-/0}))
        last=0
        page=-1
        while :; do
            page=$((page + 1))
            if ! p=$(finished_run "$dir" "$name-p$page" "$img"); then
                [ "$page" -lt "$last" ] && names+=("PAGE$page-ABSENT")
                break
            fi
            words=$(rec_file "$p")
            read -ra ws <<<"$words"
            if [ "${#ws[@]}" -lt 3 ] || [ $(((0x${words%% *} >> 8) & 255)) != 10 ]; then names+=("PAGE$page-NOT-KIND-10"); break; fi
            if [ "$page" = 0 ]; then
                per=$(((${#ws[@]} - 1) * 2))
                last=$(((need + per - 1) / per))
            fi
            for w in ${words#* }; do
                for c in $(printf '%04x %04x' $((0x$w & 0xffff)) $((0x$w >> 16))); do
                    [ "$c" = ffff ] && continue
                    # the names inside the row's filters (a filter's last character, its '*', dropped)
                    inside=$(ytools record crc "$c" | while read -r n; do
                        for f in "${fs[@]}"; do [[ $n == "${f:0:${#f}-1}"* ]] && { echo "$n"; break; }; done
                    done | paste -sd, -)
                    names+=("${inside:-crc:$c}")
                done
            done
            [ $((page + 1)) -ge "$last" ] && break
        done
        joined=$(IFS=';'; echo "${names[*]}")
        printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$sel" "$filt" "$tb" "$tp" "$tf" "$tn" "$to" "$nr" "${joined:--}" >> "$dir/results.tsv"
        echo "$name: begun $tb pass $tp fail $tf ns $tn other $to no-result $nr"
    done < "$dir/tree.txt"
    awk -F'\t' '!/^#/ { n++; for (c = 3; c <= 8; c++) if ($c != "-") s[c] += $c }
        END { printf "TALLY (%d entries): begun %d passed %d failed %d notsup %d other %d noresult %d\n", n, s[3], s[4], s[5], s[6], s[7], s[8] }' \
        "$dir/results.tsv"
    {
        echo '| entry | begun | pass | fail | notsup | other | no result | failing names |'
        echo '|---|---|---|---|---|---|---|---|'
        awk -F'\t' '!/^#/ { printf "| %s |", $1; for (c = 3; c <= 9; c++) printf " %s |", $c; printf "\n" }' "$dir/results.tsv"
    } > "$dir/rows.md"
}

# consoles_with_deqp DIRS...: the console.txt of every run that printed dEQP lines
consoles_with_deqp() {
    local d
    for d in "$@"; do
        [ -f "$d/console.txt" ] && grep -aq 'deqp: ' "$d/console.txt" && echo "$d/console.txt"
    done
}

# es2_stage1 DIR: x2's and imx8mn's whole dEQP-GLES2 tree (every tree.txt filter a
# dEQP-GLES2 one): stage 1's fields from tools/cts/es2-tree-gate.py, with
# NotSupported against the gate's lists for $BOARD (--accepted-for), or against
# BOARD_ACCEPTED alone when set; returns the gate's exit status. Any
# other board or tree: nothing printed, 0.
es2_stage1() {
    local dir=$1 table=() accepted=()
    if pi4_path; then
        # the Pi 4's rows are images (tree.txt's filter column is the table line, or there is no
        # tree.txt): the gate reads the consoles, the table says how many rows there must be
        table=(--table "$HERE/cts/pi4-full-tree.txt")
    else
        { [ "$BOARD" = x2 ] || [ "$BOARD" = imx8mn ]; } && [ -f "$dir/tree.txt" ] || return 0
    fi
    pi4_path || awk -F'\t' '/^[[:space:]]*(#|$)/ { next } { n++ } $4 !~ /^dEQP-GLES2\./ { bad = 1 } END { exit bad || !n }' \
        "$dir/tree.txt" || return 0
    [ -z "${BOARD_ACCEPTED:-}" ] || accepted=(--accepted "$BOARD_ACCEPTED")
    echo "== stage 1 (tools/cts/es2-tree-gate.py; NotSupported against ${BOARD_ACCEPTED:-the accepted lists of $BOARD})"
    python3 "$HERE/cts/es2-tree-gate.py" --accepted-for "$BOARD" "${accepted[@]}" \
        --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" "${table[@]}" "$dir"
}

cmd_tally() {
    [ $# -eq 1 ] || usage
    local dir=$1 d c rv runs=() cons=()
    if [ -f "$dir/meta.txt" ]; then
        verdict_line "$dir"
        echo "$V_LINE"
        [ -z "$V_WHY" ] || echo "  refused: $V_WHY"
        if [ -f "$dir/INDEX.txt" ]; then
            if grep -qxF "verdict: $V_LINE" "$dir/INDEX.txt"; then echo "  (INDEX.txt says the same)"
            else echo "  DIFFERS from INDEX.txt: $(sed -n 's/^verdict: //p' "$dir/INDEX.txt")"; fi
        fi
        exit "$V_RC"
    fi
    mapfile -t runs < <(run_dirs "$dir")
    [ ${#runs[@]} -gt 0 ] || die "no runs in $dir (no */meta.txt)" 2
    echo "== per run (the verdict line, recomputed from each run's files)"
    for d in "${runs[@]}"; do
        verdict_line "$d"
        echo "$V_LINE"
        [ -z "$V_WHY" ] || echo "  refused: $V_WHY"
    done
    if [ -f "$dir/tree.txt" ] && [ "$(cut -f3 "$dir/tree.txt" | head -1)" != - ]; then
        echo "== results per row (the selector form)"
        results_tsv "$dir"
        es2_stage1 "$dir"
        return
    fi
    mapfile -t cons < <(consoles_with_deqp "${runs[@]}")
    if [ ${#cons[@]} -eq 0 ]; then
        echo "== no dEQP lines in these consoles"
        pi4_path && { es2_stage1 "$dir"; return; }
        return 0
    fi
    echo "== per record (deqp-uart-tally.py)"
    for c in "${cons[@]}"; do
        # the verdict line, and (a capture that lost lines) the "Lost in capture" lines after it
        python3 "$HERE/cts/deqp-uart-tally.py" "$c" | sed '/^group /,$d'
    done
    echo "== recoveries per record (the OSAL's diag line; GPU reset lines)"
    for c in "${cons[@]}"; do
        rv=$(grep -ao 'recoveries: [0-9]*' "$c" | tail -1)
        printf '%-28s %s; GPU reset lines: %s\n' "$(basename "$(dirname "$c")")" "${rv:-no recoveries line}" \
            "$(grep -ac 'GPU reset (recovery' "$c")"
    done
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --table "${cons[@]}"
    # the Pi 4's whole tree ends with stage 1's verdict too (its exit status is the gate's)
    pi4_path && { es2_stage1 "$dir"; return; }
    return 0
}

cmd_diff() {
    [ $# -eq 2 ] || usage
    local a=$1 b=$2 base ra=() rb=() ca=() cb=()
    if [ -f "$a/results.tsv" ] && [ -f "$b/results.tsv" ]; then
        echo "DIFF against $a:"
        awk -F'\t' -v q="'" '
            function lst(f, from, to,   s, c) { s = ""; for (c = from; c <= to; c++) s = s (s == "" ? "" : ", ") q f[c] q; return "[" s "]" }
            FNR == NR { if (!/^#/) old[$1] = $0; next }
            /^#/ { next }
            { n++; split($0, nw, FS); now = lst(nw, 3, 8); nown = lst(nw, 9, NF)
              if ($1 in old) { split(old[$1], o, FS); was = lst(o, 3, 8); wasn = lst(o, 9, length(o)) }
              if (($1 in old) && was == now && wasn == nown) same++
              else printf "  e%02d now %s (names %s) was %s (names %s)\n", $1, now, nown,
                   ($1 in old) ? was : "absent", ($1 in old) ? wasn : "absent" }
            END { printf "  %d of %d entries identical\n", same, n }' "$a/results.tsv" "$b/results.tsv"
        return 0
    fi
    mapfile -t ra < <(run_dirs "$a")
    mapfile -t rb < <(run_dirs "$b")
    mapfile -t ca < <(consoles_with_deqp "${ra[@]}")
    mapfile -t cb < <(consoles_with_deqp "${rb[@]}")
    { [ ${#ca[@]} -gt 0 ] && [ ${#cb[@]} -gt 0 ]; } || die "diff needs dEQP consoles (or results.tsv) in both $a and $b" 2
    base=$TMP/statuses-a.txt
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --statuses "${ca[@]}" > "$base" ||
        die "cannot read the statuses of $a"
    python3 "$HERE/cts/deqp-uart-tally.py" --mustpass "${BOARD_MUSTPASS:-$HERE/cts/gles2-mustpass.txt}" --baseline "$base" "${cb[@]}" |
        sed "s|against $base|of $b against $a|"
}
