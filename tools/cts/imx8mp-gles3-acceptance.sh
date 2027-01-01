#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Acceptance checks c1 and c3-c8 of the i.MX8MP dEQP-GLES3 board campaign (issue
# #24), in one run. Read-only: it runs the record's checkers over the slice
# records of the campaign commit, it writes nothing. No check reads a
# document: the slices are the record (owner, 2026-12-06).
#
#   tools/cts/imx8mp-gles3-acceptance.sh [--date YYYY-MM-DD] [--commit [x2-]HASH8] [<repo root>]
#
# <repo root>  the repository whose record is checked (default: the one that
#              holds this script); the checkers are run from its tools/cts.
# --date       the campaign's start day for c3; no slice directory's date is
#              checked against it (default: the earliest <YYYY-MM-DD> that begins
#              the name of one of the campaign's slice directories, so the Verdin
#              day of a campaign whose later slices were recorded on the
#              Armadillo-X2; READMEs are not read for it).
# --commit     the campaign commit (8 hex or more, or x2-<hex> for the X2 slices
#              only). Default: the commit declared in
#              tools/cts/imx8mp-gles3-campaign.txt of <repo root> (no declaration
#              and no --commit: exit 2). Every check reads only the slices of that
#              commit, tools/cts/log/*-imx8mp-gles3-[x2-]<hash8>*-rows* and
#              the older *-x2-gles3-<hash8>*-rows* (Verdin and X2 directories both; "slice
#              <dir>: measured on ..." lines say the board), and the ES 2.0 records
#              *-imx8mp-es2-<hash8>*, *-x2-es2-<hash8>* and *-x2-gles2-<hash8>*. Slices
#              of other commits in the tree are records of other runs and are not read.
#
#   c1  imx8mp-gles3-merge.py --check over the campaign's slice directories
#       exits 0 and prints '<n> entries with a record: OK', <n> the number of
#       entries of tools/cts/imx8mp-gles3-tree.txt at the campaign commit (the
#       working tree's when git cannot give it; its 'info:' lines are
#       notes, never a failure). A slice may be the Verdin's
#       (board.sh imx8mp lines) or the Armadillo-X2's (board.sh x2 lines,
#       kexec-dev: rows of this campaign by the owner's decision of
#       2026-11-27), and a tree may mix both where merge accepts it; a slice
#       README with board.sh x2 lines must also say 'measured on the
#       Armadillo-X2' (the owner's rule: each record says so), else c1 FAILs.
#   c2  (gone) compared the copy docs/es3/imx8mp-gles3-notpass.tsv with
#       the slices; the slices are the record now (#25362).
#   c3  imx8mp-gles3-report.py --campaign <commit> --date <day> over them
#       exits 0, no PARTIAL.
#   c4  every not-pass case of the campaign has a cause: merge.py --notpass
#       over the slices, then imx8mp-gles3-compare.py --tsv --causes
#       tools/cts/imx8mp-gles3-causes.tsv (no host list) exits 0 and gives no
#       row the cause 'unclassified'. compare.py gets the entry table of c1
#       (the campaign commit's).
#   c5  every campaign slice's README.md names the campaign commit in full
#       (40 hex digits beginning with it): the record says which image it
#       measured.
#   c6  imx8mp-es2-regress.py over the campaign's ES 2.0 record directories
#       exits 0 (all 29 entries, none worse than the stage-1 baseline). Where two
#       records have an entry, an *-es2-* one is taken over an *-x2-gles2-* one.
#       A FAIL line names the directories read and the first entry that is worse
#       or missing.
#   c7  check-imx8mp-gles3-tree.py -q exits 0 and prints OK: every case of
#       the mustpass list is matched by exactly one entry of the table.
#   c8  no /dev/tty(USB|ACM), IPv4 address or login (a user name, '@',
#       a host name with a domain) in tools/cts/log/*-imx8mp-gles3-* (Verdin and
#       imx8mp-gles3-x2-), the older *-x2-gles3-*, *-imx8mp-es2-*, *-x2-gles2-*
#       and *-x2-es2-*; and imx8mp-gles3-redact.py --check over those
#       directories exits 0 (its rules are the stronger ones). c8 reads every
#       such directory, of any commit: no record may carry them. The four
#       numbers of dEQP's version directly after 'vulkan-cts-' are not an
#       address (redact.py's ACCEPT says the same).
#   p1  (not a c-check) the campaign's own commits leave the protected paths
#       alone: third_party, driver/src/v3d/generated, driver/src/pvr/generated,
#       driver/src/fw/pvr_fw_blob.h. A campaign commit is one since 38132404
#       (--since REV) that changes tools/cts/log/*imx8mp-gles3*,
#       tools/cts/imx8mp-gles3* or tools/cts/check-imx8mp-gles3*; other commits
#       may change protected paths. FAIL when a campaign commit changes one
#       (the line names commit and path), on an uncommitted edit of one, or
#       when git cannot tell (no base commit, a shallow clone cut since it).
#
# One line per check on stdout, 'c<N> ok|FAIL <detail>', then the final line
# 'summary: <ok> ok, <fail> FAIL of 8': issue #24's c2 expects exactly that
# form for the eight checks c1, c3-c8 and p1, and every check that is not ok
# counts as FAIL.
# Exit 0 only when all 8 are ok, 1 otherwise, 2 on a usage error or when no
# campaign commit is declared.
# Self-test: tools/cts/imx8mp-gles3-acceptance-selftest.sh.
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
DATE=
USAGE="usage: $0 [--date YYYY-MM-DD] [--commit [x2-]HASH8] [--since REV] [<repo root>]"
SINCE=38132404
COMMIT=
CFULL=
BOARDONLY=
while [ $# -gt 0 ]; do
	case $1 in
	--date)
		[ $# -ge 2 ] || { echo "$USAGE" >&2; exit 2; }
		DATE=$2
		shift 2
		;;
	--since)
		[ $# -ge 2 ] || { echo "$USAGE" >&2; exit 2; }
		SINCE=$2
		shift 2
		;;
	--commit)
		[ $# -ge 2 ] || { echo "$USAGE" >&2; exit 2; }
		case $2 in
		x2-*) BOARDONLY=x2; set -- "$1" "${2#x2-}" "${@:3}" ;;
		esac
		case $2 in
		[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
		*) echo "imx8mp-gles3-acceptance: --commit wants 8 or more hex digits: $2" >&2; exit 2 ;;
		esac
		COMMIT=${2:0:8}
		CFULL=$2
		shift 2
		;;
	-h | --help)
		sed -n '4,/^\[ -n/p' "$0" | sed 's/^# \{0,1\}//; /^\[ -n/d'
		exit 0
		;;
	-*)
		echo "$USAGE" >&2
		exit 2
		;;
	*)
		ROOT=$1
		shift
		;;
	esac
done
[ -d "$ROOT" ] || { echo "imx8mp-gles3-acceptance: no such directory: $ROOT" >&2; exit 2; }
ROOT=$(cd "$ROOT" && pwd)
CTS="$ROOT/tools/cts"
LOG="$CTS/log"
DECL="$CTS/imx8mp-gles3-campaign.txt"
if [ -z "$COMMIT" ]; then
	# the campaign commit is declared in one place, beside the tree
	[ -f "$DECL" ] && CFULL=$(grep -v '^[[:space:]]*\(#\|$\)' "$DECL" | head -1 | tr -d '[:space:]')
	case $CFULL in
	[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
	*) echo "imx8mp-gles3-acceptance: no campaign commit: pass --commit or declare it in tools/cts/imx8mp-gles3-campaign.txt" >&2; exit 2 ;;
	esac
	case $CFULL in *[!0-9a-f]*) echo "imx8mp-gles3-acceptance: $DECL: not a commit: $CFULL" >&2; exit 2 ;; esac
	COMMIT=${CFULL:0:8}
fi
echo "campaign $COMMIT${BOARDONLY:+ (X2 slices only)}"
FAILS=0
TOTAL=0

pres() { # pres <ok|FAIL> <detail>: the protected-path check, named p1
	TOTAL=$((TOTAL + 1))
	[ "$1" = ok ] || FAILS=$((FAILS + 1))
	printf 'p1 %s %s\n' "$1" "$2"
}
res() { # res <n> <ok|FAIL> <detail>
	TOTAL=$((TOTAL + 1))
	[ "$2" = ok ] || FAILS=$((FAILS + 1))
	printf 'c%s %s %s\n' "$1" "$2" "$3"
}
tool() { # tool <script> args... : python3 -I of a tool under the root
	local t=$1
	shift
	python3 -I "$CTS/$t" "$@"
}

shopt -s nullglob
# both shapes: Verdin '<sha8>' and Armadillo-X2 'x2-<sha8>' ('--commit x2-<sha8>': X2 only)
rows=()
[ "$BOARDONLY" = x2 ] || rows+=("$LOG"/*-imx8mp-gles3-"$COMMIT"*-rows*)
rows+=("$LOG"/*-imx8mp-gles3-x2-"$COMMIT"*-rows* "$LOG"/*-x2-gles3-"$COMMIT"*-rows*)
es2=("$LOG"/*-imx8mp-es2-*)
# es2-regress.py takes the last record of an entry: the ES 2.0 regression slices (es2) go after the X2's
# ES 2.0 tree slices (gles2)
es2c=("$LOG"/*-x2-gles2-"$COMMIT"* "$LOG"/*-imx8mp-es2-"$COMMIT"* "$LOG"/*-x2-es2-"$COMMIT"*)
# a slice is named <date>-imx8mp-gles3-[x2-]<sha8>-rows.. or, of the first X2 runs (from 2026-12-07), <date>-x2-gles3-<sha8>-rows..
gles3=("$LOG"/*-imx8mp-gles3-* "$LOG"/*-x2-gles3-*)
# the Armadillo-X2's ES 2.0 slices of any commit, for c8
x2es2=("$LOG"/*-x2-gles2-* "$LOG"/*-x2-es2-*)
shopt -u nullglob
dirs=()
for d in "${rows[@]}"; do
	[ -d "$d" ] || continue
	case " ${dirs[*]:-} " in *" $d "*) continue ;; esac
	dirs+=("$d")
done
# which board each slice was measured on: x2- in the name, or board.sh x2 lines in the README
for d in "${dirs[@]}"; do
	b=$(basename "$d")
	case $b in
	*-imx8mp-gles3-x2-* | *-x2-gles3-*) echo "slice $b: measured on the Armadillo-X2" ;;
	*)
		if [ -f "$d/README.md" ] && grep -q 'board\.sh x2 e[0-9]* rc=' "$d/README.md"; then
			echo "slice $b: measured on the Armadillo-X2"
		else
			echo "slice $b: measured on the Verdin"
		fi
		;;
	esac
done

# the entry table of c1 and c4: the campaign commit's, as merge.py takes it; the working tree's when
# git cannot give it
table=$(git -C "$ROOT" show "$CFULL:tools/cts/imx8mp-gles3-tree.txt" 2>/dev/null) ||
	table=$(cat "$CTS/imx8mp-gles3-tree.txt")

# c1
# the Armadillo-X2 slices: board.sh x2 verdict lines in the README; each must say it was measured on the X2
nx2=0 unmarked=
for d in "${dirs[@]}"; do
	case $(basename "$d") in
	*-imx8mp-gles3-x2-* | *-x2-gles3-*) ;;
	*) [ -f "$d/README.md" ] && grep -q 'board\.sh x2 e[0-9]* rc=' "$d/README.md" || continue ;;
	esac
	nx2=$((nx2 + 1))
	[ -f "$d/README.md" ] && grep -q 'measured on the Armadillo-X2' "$d/README.md" || unmarked="$unmarked $(basename "$d")"
done
if [ ${#dirs[@]} -eq 0 ]; then
	res 1 FAIL "no slice directory of the campaign $COMMIT: tools/cts/log/*-imx8mp-gles3-[x2-]$COMMIT*-rows* or *-x2-gles3-$COMMIT*-rows*"
elif [ -n "$unmarked" ]; then
	res 1 FAIL "X2 slice README without 'measured on the Armadillo-X2':$unmarked"
else
	out=$(tool imx8mp-gles3-merge.py --check "${dirs[@]}" 2>&1)
	rc=$?
	n=$(grep -cvE '^[[:space:]]*(#|$)' <<<"$table")
	if [ $rc -eq 0 ] && grep -q " $n entries with a record: OK" <<<"$out"; then
		res 1 ok "$n entries with a record: OK (${#dirs[@]} slice dirs, $nx2 measured on the Armadillo-X2)"
	else
		# merge's 'info:' lines are notes (an entry that began more cases than its mustpass): the detail is
		# its last FAIL line, else its last line that is not a note
		why=$(grep '^FAIL' <<<"$out" | tail -1)
		[ -n "$why" ] || why=$(grep -v '^info:' <<<"$out" | tail -1)
		res 1 FAIL "merge --check exit $rc: $why"
	fi
fi

# c3
# the campaign day: the earliest date that begins a campaign slice directory's name
if [ -z "$DATE" ]; then
	DATE=$(for d in "${dirs[@]}"; do basename "$d"; done |
		grep -Eo '^[0-9]{4}-[0-9]{2}-[0-9]{2}-' | LC_ALL=C sort | head -1 | cut -c1-10)
fi
if [ ${#dirs[@]} -eq 0 ]; then
	res 3 FAIL "no slice directories to report"
elif [ -z "$DATE" ]; then
	res 3 FAIL "no campaign day: pass --date, or name a slice directory of the campaign <YYYY-MM-DD>-..."
else
	out=$(tool imx8mp-gles3-report.py --campaign "$COMMIT" --date "$DATE" "${dirs[@]}" 2>&1)
	rc=$?
	if [ $rc -ne 0 ]; then
		why=$(sed -n '/^  problem: /{s///p;q;}' <<<"$out")
		res 3 FAIL "report exit $rc: ${why:-$(printf '%s\n' "$out" | tail -1)}"
	elif grep -q PARTIAL <<<"$out"; then
		res 3 FAIL "report says PARTIAL"
	else
		res 3 ok "report for $DATE: no PARTIAL"
	fi
fi

# c4: every not-pass case the campaign's records name has a cause in the cause map
if [ ${#dirs[@]} -eq 0 ]; then
	res 4 FAIL "no slice directories to triage"
elif ! np=$(tool imx8mp-gles3-merge.py --notpass "${dirs[@]}" 2>/dev/null); then
	res 4 FAIL "merge --notpass failed"
elif ! cmp=$(tool imx8mp-gles3-compare.py --tsv --causes "$CTS/imx8mp-gles3-causes.tsv" \
	--table /dev/fd/3 /dev/stdin /dev/null <<<"$np" 3<<<"$table" 2>/dev/null); then
	res 4 FAIL "compare.py --causes failed over the campaign's not-pass list"
else
	rows=$(grep -v '^#' <<<"$cmp" | grep -c .)
	uncl=$(grep -v '^#' <<<"$cmp" | awk -F'\t' '$2 == "unclassified"' | grep -c .)
	if [ "$uncl" -eq 0 ]; then
		res 4 ok "every one of $rows not-pass case(s) of the campaign has a cause in imx8mp-gles3-causes.tsv"
	else
		grep -v '^#' <<<"$cmp" | awk -F'\t' '$2 == "unclassified"' | head -5 | cut -c1-200 >&2
		res 4 FAIL "$uncl of $rows not-pass case(s) of the campaign are unclassified in imx8mp-gles3-causes.tsv (first: $(grep -v '^#' <<<"$cmp" | awk -F'\t' '$2 == "unclassified" {print $5; exit}'))"
	fi
fi

# c5: each slice's README names the full campaign commit
unnamed=
for d in "${dirs[@]}"; do
	[ -f "$d/README.md" ] && grep -Eo '[0-9a-f]{40}' "$d/README.md" | grep -q "^$CFULL" || unnamed="$unnamed $(basename "$d")"
done
if [ ${#dirs[@]} -eq 0 ]; then
	res 5 FAIL "no slice directories to read"
elif [ -n "$unnamed" ]; then
	res 5 FAIL "slice README without the full commit $COMMIT...:$unnamed"
else
	res 5 ok "every campaign slice README names the full commit $COMMIT..."
fi

# c6: the ES 2.0 regression rows of the campaign commit against the stage-1 baseline
e2d=()
for d in "${es2c[@]}"; do [ -d "$d" ] && e2d+=("$d"); done
if [ ${#e2d[@]} -eq 0 ]; then
	res 6 FAIL "no ES 2.0 record of the campaign: tools/cts/log/*-imx8mp-es2-$COMMIT*, *-x2-es2-$COMMIT* or *-x2-gles2-$COMMIT*"
else
	out=$(tool imx8mp-es2-regress.py "${e2d[@]}" 2>&1)
	rc=$?
	if [ $rc -eq 0 ]; then
		res 6 ok "imx8mp-es2-regress.py: $(printf '%s\n' "$out" | tail -1)"
	else
		first=$(grep -m1 -E '^e[0-9]+ (WORSE|missing)' <<<"$out")
		res 6 FAIL "imx8mp-es2-regress.py exit $rc: $(printf '%s\n' "$out" | tail -1 | cut -c1-240) (read: ${e2d[*]##*/}${first:+; first: $first})"
	fi
fi

# c7
out=$(tool check-imx8mp-gles3-tree.py -q 2>&1)
rc=$?
if [ $rc -eq 0 ] && grep -Eq '(^|[^A-Za-z])OK([^A-Za-z]|$)' <<<"$out"; then
	res 7 ok "every mustpass case matched exactly once"
else
	res 7 FAIL "check-imx8mp-gles3-tree.py -q exit $rc: $(printf '%s\n' "$out" | tail -1)"
fi

# c8
if [ ${#gles3[@]} -eq 0 ] && [ ${#es2[@]} -eq 0 ] && [ ${#x2es2[@]} -eq 0 ]; then
	res 8 ok "no imx8mp log directory to scan"
else
	c8re='/dev/tty(USB|ACM)|([0-9]{1,3}\.){3}[0-9]{1,3}(:[0-9]+)?|[A-Za-z0-9._-]+@[A-Za-z0-9-]+\.[A-Za-z]'
	# the files with a match, then each again with the dEQP version taken out (the rest of its line stays)
	hits=$(grep -rEIlZ -e "$c8re" -- "${gles3[@]}" "${es2[@]}" "${x2es2[@]}" 2>/dev/null |
		while IFS= read -r -d '' f; do
			sed -E 's/vulkan-cts-([0-9]{1,3}\.){3}[0-9]{1,3}([^0-9.:]|\.[^0-9]|\.$|:[^0-9]|:$|$)/vulkan-cts-V\2/g' "$f" |
				grep -aEn -e "$c8re" | while IFS= read -r l; do printf '%s:%s\n' "$f" "$l"; done
		done)
	rout=$(tool imx8mp-gles3-redact.py --check "${gles3[@]}" "${es2[@]}" "${x2es2[@]}" 2>&1)
	rrc=$?
	if [ -n "$hits" ]; then
		head -5 <<<"$hits" | cut -c1-200 >&2
		res 8 FAIL "$(printf '%s\n' "$hits" | wc -l) line(s) match (first: $(head -1 <<<"$hits" | cut -d: -f1,2))"
	elif [ $rrc -ne 0 ]; then
		head -5 <<<"$rout" | cut -c1-200 >&2
		res 8 FAIL "redact --check exit $rrc: $(printf '%s\n' "$rout" | tail -1)"
	else
		res 8 ok "no device path, address or login in the imx8mp logs; redact --check clean"
	fi
fi

# p1: the campaign's own commits (and uncommitted edits) leave the protected paths alone; other
# plans' commits are not this campaign's business
prot=(third_party driver/src/v3d/generated driver/src/pvr/generated driver/src/fw/pvr_fw_blob.h)
# p1log: every commit of SINCE..HEAD as '@<hash>' and the paths it changes (a merge: its own changes)
p1log() {
	git -C "$ROOT" -c core.quotepath=false log --no-show-signature --no-renames --diff-merges=combined \
		--name-only --format='@%h' "$SINCE..HEAD"
}
shallow=$(git -C "$ROOT" rev-parse --is-shallow-repository 2>/dev/null)
if ! git -C "$ROOT" rev-parse -q --verify "$SINCE^{commit}" >/dev/null 2>&1; then
	why=
	[ "$shallow" = true ] && why=" (a shallow clone)"
	pres FAIL "cannot tell: no commit $SINCE in $ROOT$why"
elif [ "$shallow" = true ] &&
	git -C "$ROOT" rev-list "$SINCE..HEAD" | grep -qxFf "$(git -C "$ROOT" rev-parse --path-format=absolute --git-path shallow)"; then
	pres FAIL "cannot tell: a shallow clone whose history is cut since $SINCE"
elif ! stat=$(git -C "$ROOT" diff --stat HEAD -- "${prot[@]}" 2>&1); then
	pres FAIL "git diff failed: $(printf '%s\n' "$stat" | tail -1)"
elif ! log=$(p1log 2>&1); then
	pres FAIL "git log failed: $(printf '%s\n' "$log" | tail -1)"
else
	# '<hash> <path>' for every protected path a campaign commit changes
	bad=$(awk -v prot="${prot[*]}" '
		function flush(  i) { if (own) for (i = 1; i <= n; i++) print commit, hit[i]; own = n = 0 }
		BEGIN { np = split(prot, p, " ") }
		/^@/ { flush(); commit = substr($0, 2); next }
		{ sub(/^"/, "") }
		/^tools\/cts\/(log\/[^\/]*imx8mp-gles3|(check-)?imx8mp-gles3)/ { own = 1 }
		{ for (i = 1; i <= np; i++) if ($0 == p[i] || index($0, p[i] "/") == 1) hit[++n] = $0 }
		END { flush() }' <<<"$log")
	if [ -n "$bad" ]; then
		printf '%s\n' "$bad" >&2
		pres FAIL "campaign commit(s) touched protected paths since $SINCE: $(head -1 <<<"$bad") ($(wc -l <<<"$bad") commit/path pair(s))"
	elif [ -n "$stat" ]; then
		printf '%s\n' "$stat" >&2
		pres FAIL "uncommitted edits of protected paths: $(printf '%s\n' "$stat" | tail -1)"
	else
		pres ok "no campaign commit since $SINCE and no uncommitted edit touches a protected path"
	fi
fi

# 'summary: <ok> ok, <fail> FAIL of 8': the exact final line issue #24's c2
# criterion expects. The 8 is the campaign's eight checks (c1, c3-c8 and
# p1), not the number of lines this run printed: a check that is not ok
# (FAIL, gap, or one that did not run at all) counts as FAIL, so a campaign
# that is not finished can never print 0 FAIL. Exit 0 only when all 8 are ok.
OKS=$((TOTAL - FAILS))
[ $TOTAL -lt 8 ] && FAILS=$((FAILS + 8 - TOTAL))
echo "summary: $OKS ok, $FAILS FAIL of 8"
[ $FAILS -eq 0 ] && [ $TOTAL -eq 8 ]
