# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The definition of a row, for a change of the script: the row's
# declarations, its command, the functions the command reaches and the
# variables they name, and the machinery outside every row. A part of
# tools/check.sh.

# The definition of a row, for a change of this script (rows_changed_by_script):
# row_def <label> <uses> <key spec> <needs> <command...> prints it. The
# functions are those defined when the row's step runs (a row's process
# cannot call one defined after it); the values are those of that moment.
# The run's own paths (its pid, its jobserver directory) are written as
# <pid> and <js>, so two runs of one script list the same text.
#
# The shell writes each text to one process (ROW_DEFS_FD, row_defs_hash),
# which hashes it and prints the `rowdef` and `machinery` lines. The shell
# side uses builtins only: a few forks per row (a pipe, sed, sort, sha256sum)
# made a listing of about 820 rows take 27 s (now about 7 s), and the
# scope self-test lists a script many times.
declare -A ROW_DEF_FNS=() FN_TOKENS=() FN_LOCALS=()
ROW_DEF_CLOSURE=()
# row_defs_hash <pid>: reads the texts from stdin and prints one line per
# text, in order: `rowdef<TAB><label><TAB><sha256>` for a row,
# `machinery<TAB>fn:<name><TAB><sha256>` for a function of the machinery. A
# text starts at a line `\036row<TAB><js dir><TAB><label>` or
# `\036machinery<TAB><js dir><TAB><name>`. In a row's text, `\036env`
# starts the exported variables (the run's own ones are left out),
# `\036fn<TAB><name>` one function of its closure (hashed in the order of
# their names) and `\036vars` the values of the words those functions name,
# in the order of the words. <js dir> and <pid> are written as <js> and
# <pid>.
row_defs_hash() {
  python3 -I -c '
import hashlib, re, sys
pid = re.compile(r"(^|[^0-9])" + re.escape(sys.argv[1]) + r"([^0-9]|$)")
skip_env = re.compile(r"declare -x (OLDPWD|_|MAKEFLAGS|CARGO_MAKEFLAGS|YAKOGL_CHECK_MEM_BUDGET_MB|YAKOGL_CHECK_ROWS_AT|YAKOGL_CHECK_ROW_FNS)(=|$)")
out = sys.stdout
def done(t):
    if t is None:
        return
    kind, name, js, head, env, fns, vals = t
    lines = head + [l for l in env if not skip_env.match(l)]
    for f in sorted(fns):
        lines += fns[f]
    lines += vals
    text = "".join(pid.sub(r"\1<pid>\2", l.replace(js, "<js>")) + "\n" for l in lines)
    h = hashlib.sha256(text.encode("utf-8", "surrogateescape")).hexdigest()
    out.write("rowdef\t%s\t%s\n" % (name, h) if kind == "row" else "machinery\tfn:%s\t%s\n" % (name, h))
t = None
cur = None
for line in sys.stdin.buffer.read().decode("utf-8", "surrogateescape").split("\n")[:-1]:
    if line.startswith("\036"):
        w = line[1:].split("\t", 2)
        if w[0] == "row":
            done(t)
            t = ("row", w[2], w[1], [], [], {}, [])
            cur = t[3]
        elif w[0] == "machinery":
            done(t)
            t = ("machinery", w[2], w[1], [], [], {}, [])
            cur = t[3]
        elif w[0] == "env":
            cur = t[4]
        elif w[0] == "fn":
            cur = t[5].setdefault(w[1], [])
        elif w[0] == "vars":
            cur = t[6]
        continue
    cur.append(line)
done(t)
' "$1"
}
if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ]; then
  exec {ROW_DEFS_FD}> >(row_defs_hash "$$")
  ROW_DEFS_PID=$!
fi
# YAKOGL_CHECK_ROW_FNS=<file> (tools/check_reads.py fns, from the reads
# record; reads_plan, tools/gate/change.sh): the functions of the gate each
# row's shells ran in the recording run, a line `<label><TAB><name>...`. A
# row listed there is defined by those functions (row_def_ran), not by the
# closure of its command's words: a word of a body names more than a row
# runs (issue #30781). Both scripts a reads plan compares get the same file.
declare -A ROW_FNS_RAN=()
if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ] && [ -n "${YAKOGL_CHECK_ROW_FNS-}" ]; then
  while IFS=$'\t' read -r row_fns_label row_fns_names; do
    ROW_FNS_RAN[$row_fns_label]=$row_fns_names
  done < "$YAKOGL_CHECK_ROW_FNS"
  unset row_fns_label row_fns_names
fi
# YAKOGL_CHECK_ROW_KEY_VALUE=<file> (script_rows_changed in its `rows` mode,
# tools/gate/change.sh; given to this script only, never to the record's):
# TEST_TREE_PATHS as the reads record's commit has it, one `declare -p`
# text. A row that has the list only through the test cache's key
# (closure_key_only) is defined with that value in place of this script's, so
# a difference in the list alone is none in the row's definition. Why that
# is safe: test_tree_key hashes the listing of those paths, and cargo_test
# puts the hash in a binary's cache key, which decides whether a binary that
# passed on main runs again, never what the row builds, runs or reads (a
# recording run skips no binary and makes the key outside the trace). The
# value goes into the text that is compared, it is not left out of it: the
# record's own script, one from before this rule too, prints the list in its
# rows, and the two texts are the same only when the rest is.
ROW_DEF_KEY_VALUE=
if [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ] && [ -n "${YAKOGL_CHECK_ROW_KEY_VALUE-}" ]; then
  ROW_DEF_KEY_VALUE=$(cat "$YAKOGL_CHECK_ROW_KEY_VALUE")
fi
# not in a row's environment: the record's script is listed without it
unset YAKOGL_CHECK_ROW_KEY_VALUE
# fn_tokens <function>: the words of its body, and the names it declares
# local (kept: a body does not change). Of the words, FN_CALLS keeps those
# that name a function of this script (or one defined when the first body
# is read), FN_VARS those that may name a value of the definition (not a
# local, not volatile). The closure and the text walk these short lists, not
# every word of every body for every row.
declare -A FN_CALLS=() FN_VARS=() SCRIPT_FNS=()
# script_fns: SCRIPT_FNS, the names of the functions defined now (those
# from the environment included) and of those this script and its parts define (some
# only further down); made once
script_fns() {
  [ "${#SCRIPT_FNS[@]}" -eq 0 ] || return 0
  local w
  for w in $(compgen -A function; gate_script_text | grep -oE '^[[:space:]]*[A-Za-z_][A-Za-z0-9_]*\(\)' | tr -d ' \t()'); do
    SCRIPT_FNS[$w]=1
  done
}
fn_tokens() {
  [ -n "${FN_TOKENS[$1]+x}" ] && return
  local w
  script_fns
  FN_TOKENS[$1]=" $(declare -f -- "$1" | grep -oE '[A-Za-z_][A-Za-z0-9_]*' | sort -u | tr '\n' ' ')"
  FN_LOCALS[$1]=" $(declare -f -- "$1" | sed -nE 's/^[[:space:]]*(local|declare)( -[A-Za-z]+)* (.*)$/\3/p' |
    grep -oE '(^| )[A-Za-z_][A-Za-z0-9_]*' | tr -d ' ' | sort -u | tr '\n' ' ') "
  FN_CALLS[$1]=
  FN_VARS[$1]=
  for w in ${FN_TOKENS[$1]}; do
    [ -n "${SCRIPT_FNS[$w]-}" ] && FN_CALLS[$1]+=" $w"
    case "$ROW_DEF_VOLATILE${FN_LOCALS[$1]}" in *" $w "*) ;; *) FN_VARS[$1]+=" $w" ;; esac
  done
}
# row_def_closure <word>...: ROW_DEF_CLOSURE, the functions the words name
# and those their bodies name, to the end; each is noted in ROW_DEF_FNS.
row_def_closure() {
  local -A seen=()
  local f g queue=()
  script_fns
  {
    for f in "$@"; do [ -n "$f" ] && [ -n "${SCRIPT_FNS[$f]-}" ] && [ -z "${seen[$f]-}" ] && declare -F -- "$f" && seen[$f]=1 && queue+=("$f"); done
    while [ "${#queue[@]}" -gt 0 ]; do
      f=${queue[0]}
      queue=("${queue[@]:1}")
      fn_tokens "$f"
      for g in ${FN_CALLS[$f]}; do
        [ -z "${seen[$g]-}" ] && declare -F -- "$g" && seen[$g]=1 && queue+=("$g")
      done
    done
  } > /dev/null
  ROW_DEF_CLOSURE=()
  for f in "${!seen[@]}"; do ROW_DEF_CLOSURE+=("$f"); ROW_DEF_FNS[$f]=1; done
}
# row_def_ran <label> <key words>...: ROW_DEF_CLOSURE, the functions row
# <label> ran in the recording run (ROW_FNS_RAN) that are defined now, with
# the closure of its key spec's words (the key is made in the gate's own
# shell, not the row's). The row's shell runs the same commands when its
# declarations, its command, its environment, the bodies of the functions
# it ran and the values they name are the same, and so it runs no other
# function.
row_def_ran() {
  local label=$1 f
  shift
  row_def_closure "$@"
  script_fns
  for f in ${ROW_FNS_RAN[$label]}; do
    [ -n "${SCRIPT_FNS[$f]-}" ] && declare -F -- "$f" > /dev/null || continue
    # a function the key's closure holds is there already
    case " ${ROW_DEF_CLOSURE[*]} " in *" $f "*) continue ;; esac
    # its words, for the values it names (closure_vars)
    fn_tokens "$f"
    ROW_DEF_CLOSURE+=("$f")
    ROW_DEF_FNS[$f]=1
  done
}
# closure_vars: each word that a function of the closure names as a value
# (FN_VARS), once and sorted: CLOSURE_VARS[" <the closure's names>"] (a
# space first: an empty closure is a key too) holds those that name no
# function of the script, CLOSURE_FN_VARS[...] the others (a value only
# while no such function is defined).
# CLOSURE_KEY_ONLY[...] is 1 when closure_key_only holds.
declare -A CLOSURE_VARS=() CLOSURE_FN_VARS=() CLOSURE_KEY_ONLY=()
closure_vars() {
  local -A seen=()
  local f v vars=() fn_vars=()
  for f in "${ROW_DEF_CLOSURE[@]}"; do
    for v in ${FN_VARS[$f]}; do
      [ -z "${seen[$v]-}" ] || continue
      seen[$v]=1
      if [ -n "${SCRIPT_FNS[$v]-}" ]; then fn_vars+=("$v"); else vars+=("$v"); fi
    done
  done
  CLOSURE_KEY_ONLY[" ${ROW_DEF_CLOSURE[*]}"]=
  ! closure_key_only || CLOSURE_KEY_ONLY[" ${ROW_DEF_CLOSURE[*]}"]=1
  CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]=
  CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]=
  [ "${#vars[@]}" -eq 0 ] || CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]=$(printf '%s\n' "${vars[@]}" | LC_ALL=C sort | tr '\n' ' ')
  [ "${#fn_vars[@]}" -eq 0 ] || CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]=$(printf '%s\n' "${fn_vars[@]}" | LC_ALL=C sort | tr '\n' ' ')
}
# closure_key_only: 0 when the closure's functions have TEST_TREE_PATHS
# (KEY_LIST, tools/gate/change.sh) only for the test cache's key: none but
# test_tree_key names the list, and none but cargo_test names
# test_tree_key. Any other reader (tree_key_scan, which passes the list to
# its program) keeps the list in the row's definition.
closure_key_only() {
  local f
  for f in "${ROW_DEF_CLOSURE[@]}"; do
    case "$f" in test_tree_key) ;; *) case "${FN_VARS[$f]} " in *" $KEY_LIST "*) return 1 ;; esac ;; esac
    case "$f" in test_tree_key | cargo_test) ;; *) case "${FN_CALLS[$f]} " in *" test_tree_key "*) return 1 ;; esac ;; esac
  done
}
# The variables the gate changes as it plans, its start time (gate_t0, a
# second more or less as the host is busy), those of the host's free memory
# at the start (the compilers' budget, also as YAKOGL_CHECK_MEM_BUDGET_MB,
# which order_runs reads), the set-up's loop over old jobserver
# directories, and bash's own: never part of a definition, and neither is a
# name the function declares local.
ROW_DEF_VOLATILE=" ROW_FNS_RAN ROW_DEF_KEY_VALUE YAKOGL_CHECK_ROW_KEY_VALUE SELF SLOTS budget avail YAKOGL_CHECK_MEM_BUDGET_MB per d d_pid gate_t0 ROW_DEFS_FD ROW_DEFS_PID entries shown oks fails gaps skips rows_cached clippy_left_n only_left_n until_left_n stop_left_n FAILED_ROWS rc ROW_SCOPES ROW_TESTS ROW_USES ROW_KEY ROW_NEEDS ROW_NEEDS_HOW ROW_WEIGHT POOL_W LANE_W LANE_R LANE_SKIPPED LANE_SEEN LANE_SKIPPED_ONLY LANE_PULL FOR_READERS ONLY_PULLER_LEFT ROW_DEF_FNS ROW_DEF_CLOSURE FN_TOKENS ROW_DEPS BASH BASHOPTS BASHPID BASH_ARGC BASH_ARGV BASH_COMMAND BASH_LINENO BASH_SOURCE BASH_SUBSHELL EPOCHREALTIME EPOCHSECONDS FUNCNAME LINENO PIPESTATUS RANDOM SRANDOM SECONDS _ "
# row_def <label> <uses> <key spec> <needs> <command...>: the text, with
# ROW_DEF_CLOSURE made for this row, to row_defs_hash.
row_def() {
  local label=$1 uses=$2 key=$3 needs=$4 f v
  shift 4
  {
    printf '\036row\t%s\t%s\n' "${JS_DIR-/nonexistent-js}" "$label"
    echo "label $label"
    printf 'command'; printf ' %q' "$@"; echo
    echo "scope $ROW_SCOPES"
    echo "tests $ROW_TESTS"
    echo "uses $uses"
    echo "rowkey $key"
    echo "needs $needs"
    printf '\036env\n'
    export -p
    for f in "${ROW_DEF_CLOSURE[@]}"; do
      printf '\036fn\t%s\n' "$f"
      declare -f -- "$f"
    done
    [ -n "${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]+x}" ] || closure_vars
    # the record's list, as a local of this function (`declare` in a
    # function), which the `declare -p` below prints; a command or a key
    # spec that names the key's function itself keeps this script's
    if [ -n "$ROW_DEF_KEY_VALUE" ] && [ -n "${CLOSURE_KEY_ONLY[" ${ROW_DEF_CLOSURE[*]}"]}" ]; then
      case " $* $key " in *" test_tree_key "*) ;; *) eval "$ROW_DEF_KEY_VALUE" ;; esac
    fi
    printf '\036vars\n'
    # one call for the words (a word that is no variable prints nothing; no
    # word, no call: `declare -p` alone prints every variable)
    # shellcheck disable=SC2086  # the names are words
    [ -z "${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]}" ] || declare -p -- ${CLOSURE_VARS[" ${ROW_DEF_CLOSURE[*]}"]}
    for v in ${CLOSURE_FN_VARS[" ${ROW_DEF_CLOSURE[*]}"]}; do
      declare -F -- "$v" > /dev/null || declare -p -- "$v"
    done
  } >&"$ROW_DEFS_FD" 2>/dev/null
}
# row_defs_end: the machinery, one line per part: `setup` (the set-up's
# statements outside its functions, as bash parses them, with the value of
# each constant they assign left out: setup_split), `data:<name>` for each
# such constant that the machinery reads or whose readers are not known
# (setup_data_keys), `shell` (the statements below the
# rows line, a part's there included, that change the shell itself) and `fn:<name>` for each function
# no row's closure holds. The commit the rows are listed at (YAKOGL_CHECK_ROWS_AT) is not
# part of a row's environment: the two scripts compared differ in it.
row_defs_end() {
  local f src=$SELF line st mach=()
  line=$(grep -n '^# ==== the rows ====$' "$src" | cut -d: -f1)
  [ "$(printf '%s\n' "$line" | grep -c .)" = 1 ] || { echo "row_defs_end: no single rows line in $src" >&2; exit 1; }
  # the set-up: this script above the rows line, its parts in their places
  st=$(set -o pipefail; gate_script_text "$line" | setup_statements) || exit 1
  setup_split "$st" || { echo "row_defs_end: the set-up of $src does not parse" >&2; exit 1; }
  printf 'machinery\tsetup\t%s\n' "$(printf '%s\n' "$SETUP_FLOW" | sha256sum | cut -c1-64)"
  printf 'machinery\tshell\t%s\n' "$(gate_script_text | sed -n '/^# ==== the rows ====$/,$p' | grep -E '^(cd|exec|trap|umask|ulimit|set|shopt|source|\.) ' | sha256sum | cut -c1-64)"
  for f in $(compgen -A function | sort); do
    [ -n "${ROW_DEF_FNS[$f]-}" ] || mach+=("$f")
  done
  setup_data_keys "${mach[@]}" || exit 1
  for f in "${mach[@]}"; do
    printf '\036machinery\t%s\t%s\n' "${JS_DIR-/nonexistent-js}" "$f"
    declare -f -- "$f"
  done >&"$ROW_DEFS_FD"
  exec {ROW_DEFS_FD}>&-
  wait "$ROW_DEFS_PID"
  exit
}
# setup_statements: stdin without its functions, its comment lines and its
# blank lines (kept when it holds a here-document, whose lines are data). A function starts at a
# line `name() {` or `name() (` in column 0 and ends at the next line that is
# `}` or `)` alone (or on its own line, a one-line function); a function whose end is not found, or a function line
# inside another, fails it (and so selects every row).
setup_statements() {
  local text
  text=$(awk '
    !inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({].*[})]$/ { next }
    !inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({]/ { inf = 1; next }
    inf && /^[A-Za-z_][A-Za-z0-9_]*\(\) *[({]/ { bad = 1 }
    inf && /^[})]$/ { inf = 0; next }
    !inf { print }
    END { if (inf || bad) { print "setup_statements: a function without its end" > "/dev/stderr"; exit 1 } }') || return 1
  if grep -qE '(^|[^<])<<-?[^<]' <<<"$text"; then
    printf '%s\n' "$text"
  else
    printf '%s\n' "$text" | grep -vE '^[[:space:]]*(#|$)'
  fi
}
# setup_split <statements>: the set-up's statements (setup_statements) as
# two parts. SETUP_DATA[<name>]: each constant the set-up assigns at its top
# level, a line `<name>=<value>` or `<name>=(` ... `)` whose value bash
# parses into words with no expansion in them (no `$`, no backquote, no
# unquoted glob), as bash prints it. SETUP_FLOW: the rest, with each such
# assignment in its place as `<name>=` (or `<name>=()`), as bash prints it
# (gate_parsed_text): what the set-up does, without its comments, its
# blank lines, its layout and the values of its constants. So a change of a
# comment or of the layout changes neither part; a change of a constant's
# value changes only SETUP_DATA, which reaches the rows that read it
# (setup_data_keys); an assignment added, removed or moved, and any other
# statement, change SETUP_FLOW, which reaches every row.
#
# Whether a line is an assignment at the set-up's top level (not a line of a
# multi-line string, not inside an `if`, a loop or a group) is bash's to
# say (setup_probe): the text is parsed, not run, with each such line (and
# its array's lines) set apart as a function of its own, nested in one
# function that holds the whole text; only a line at the top level makes a
# function at the top level of that one, holding the one assignment.
# Nothing of the text is run: eval only defines the outer function, which
# is never called.
declare -A SETUP_DATA=()
SETUP_FLOW=
setup_split() {
  local -a l flow=() cand=()
  local -A stmts=() top=()
  local i j n name stmt IFS=$'\n'
  local word='([A-Za-z0-9_./,:=+@%-]|'\''[^'\'']*'\''|"[^"$`\\]*")+'
  mapfile -t l <<<"$1"
  n=${#l[@]}
  SETUP_DATA=()
  # the candidates: a line in column 0 that assigns (not the continuation
  # of the line before) and, with its array's lines, parses alone as one
  # assignment of a constant
  i=0
  while [ "$i" -lt "$n" ]; do
    if [[ ${l[i]} =~ ^([A-Za-z_][A-Za-z0-9_]*)= ]] && { [ "$i" -eq 0 ] || [[ ${l[i - 1]} != *\\ ]]; }; then
      name=${BASH_REMATCH[1]}
      j=$i
      if [ "${l[i]}" = "$name=(" ]; then
        j=$((i + 1))
        while [ "$j" -lt "$n" ] && [ "${l[j]}" != ")" ]; do j=$((j + 1)); done
      fi
      if [ "$j" -lt "$n" ] && stmt=$(gate_parsed_text "${l[*]:i:j-i+1}"); then
        stmt=${stmt#*$'\n    :;\n    '}
        stmt=${stmt%$'\n}'}
        if [[ $stmt =~ ^$name=($word)?$ || $stmt =~ ^$name=\((($word)( $word)*)?\)$ ]]; then
          cand+=("$i $j $name")
          stmts[$i]=$stmt
          i=$((j + 1))
          continue
        fi
      fi
    fi
    i=$((i + 1))
  done
  # which of them are at the top level: all in one parse, or, when that one
  # does not parse (a candidate inside a block), each alone
  if [ "${#cand[@]}" -gt 0 ] && ! setup_probe "${cand[@]}"; then
    for i in "${cand[@]}"; do setup_probe "$i" || :; done
  fi
  i=0
  while [ "$i" -lt "$n" ]; do
    if [ -n "${top[$i]-}" ]; then
      IFS=" " read -r i j name <<<"${top[$i]}"
      SETUP_DATA[$name]+=${stmts[$i]}$'\n'
      case "${stmts[$i]#"$name="}" in "("*) flow+=("$name=()") ;; *) flow+=("$name=") ;; esac
      i=$((j + 1))
    else
      flow+=("${l[i]}")
      i=$((i + 1))
    fi
  done
  SETUP_FLOW=$(gate_parsed_text "${flow[*]}") || return 1
}
# setup_probe "<first line> <last line> <name>"...: with setup_split's l,
# stmts and top (bash's dynamic scope), top[<first line>] for each of the
# candidates that is an assignment at the top level of the text: the text
# parsed with each candidate's lines in a function of its own
# (gate_probe_d<first line>), the lines between them in others, all inside
# gate_probe_outer; a candidate is at the top level when bash prints its
# function at the top level of gate_probe_outer with the candidate's
# statement alone in it. 1 when the text does not parse so. No line of this
# function's own text is a `}` alone, which setup_statements would take for
# its end: the text's lines are joined by IFS, a newline.
setup_probe() {
  local -a text=() out=() body
  local c i j name at=0 x y
  for c in "$@"; do
    IFS=" " read -r i j name <<<"$c"
    text+=("${l[@]:at:i-at}" "}" "gate_probe_d$i() {" ":" "${l[@]:i:j-i+1}" "}" "gate_probe_r$i() {" ":")
    at=$((j + 1))
  done
  text+=("${l[@]:at}")
  eval "gate_probe_outer() {${IFS}gate_probe_h() {${IFS}:${IFS}${text[*]}${IFS}}${IFS}}" 2> /dev/null || return 1
  mapfile -t out < <(declare -f gate_probe_outer)
  unset -f gate_probe_outer
  for ((x = 0; x < ${#out[@]}; x++)); do
    [[ ${out[x]} =~ ^"    function gate_probe_d"([0-9]+)" () "$ ]] || continue
    i=${BASH_REMATCH[1]}
    [ "${out[x + 1]-}" = "    { " ] && [ "${out[x + 2]-}" = "        :;" ] || continue
    body=()
    for ((y = x + 3; y < ${#out[@]}; y++)); do
      [ "${out[y]}" != "    };" ] || break
      body+=("${out[y]}")
    done
    for c in "$@"; do
      IFS=" " read -r j _ _ <<<"$c"
      [ "$j" = "$i" ] || continue
      [ "${body[*]-}" != "        ${stmts[$i]}" ] || top[$i]=$c
    done
  done
  return 0
}
# gate_parsed_text <statements>: the statements as bash prints them, once
# parsed as the body of a function (comments, blank lines and layout gone;
# a here-document's lines and a string's are kept as they are); 1 when they
# do not parse. Nothing of them is run.
gate_parsed_text() {
  local nl=$'\n'
  eval "gate_parsed_body() {$nl:$nl$1$nl}" 2> /dev/null || return 1
  declare -f gate_parsed_body
  unset -f gate_parsed_body
}
# setup_data_keys <machinery function>...: a line
# `machinery<TAB>data:<name><TAB><sha256>` for each constant of the set-up
# (SETUP_DATA) that is not only the rows' to read: its name is a word of
# the set-up's other statements (SETUP_FLOW, its own `<name>=` aside), of
# the statements below the rows line outside the functions, or of a
# function of the machinery; or no function of any row's closure names it
# (its readers are not known). A constant only the functions of rows name
# is no line: its value is part of each of those rows' definitions
# (closure_vars, row_def), so a change of it runs those rows, not every row.
setup_data_keys() {
  local name f words rows=" "
  [ "${#SETUP_DATA[@]}" -gt 0 ] || return 0
  words=" $(set -o pipefail; {
    printf '%s\n' "$SETUP_FLOW" | grep -vE '^    [A-Za-z_][A-Za-z0-9_]*=(\(\))?;?$'
    gate_script_text | sed -n '/^# ==== the rows ====$/,$p' | setup_statements || exit 1
    [ "$#" -eq 0 ] || declare -f -- "$@"
  } | grep -oE '[A-Za-z_][A-Za-z0-9_]*' | sort -u | tr '\n' ' ') " || return 1
  for f in "${!ROW_DEF_FNS[@]}"; do rows+="${FN_VARS[$f]-} "; done
  for name in $(printf '%s\n' "${!SETUP_DATA[@]}" | LC_ALL=C sort); do
    case "$words" in *" $name "*) ;; *) case "$rows" in *" $name "*) continue ;; esac ;; esac
    printf 'machinery\tdata:%s\t%s\n' "$name" "$(printf '%s' "${SETUP_DATA[$name]}" | sha256sum | cut -c1-64)"
  done
}
