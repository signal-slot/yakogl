# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The input key of a row that passed on main (row_cached, row_record) and
# the parts a key is made of: trees, files, tables, programs, the
# toolchain. A part of tools/check.sh.

# row_cached <n> <key spec> <command...>: 0 when the row passed on main with
# this key (its recorded log becomes n.out, the verdict `cached <commit>`).
# A key that cannot be made leaves the verdict `fail` and the reason in n.out.
row_cached() {
  local n=$1 spec=$2 h entry
  shift 2
  if ! row_key "$spec" "$@" > "$ROWS/$n.key" 2> "$ROWS/$n.key.err"; then
    { echo "check.sh: the row's input key could not be made ($spec):"; cat "$ROWS/$n.key.err"; } > "$ROWS/$n.out"
    echo fail > "$ROWS/$n.verdict"
    return 1
  fi
  h=$(sha256sum < "$ROWS/$n.key" | cut -c1-64)
  echo "$h" > "$ROWS/$n.keyhash"
  entry="$TEST_OK_DIR/rows/$h"
  [ -s "$entry" ] && [ -f "$entry.log" ] || return 1
  cp "$entry.log" "$ROWS/$n.out" || return 1
  echo "cached $(head -1 "$entry")" > "$ROWS/$n.verdict"
}

# row_record <n>: a row that passed is recorded under its key, when this is
# a run on main (YAKOGL_CHECK_RECORD=<commit>).
row_record() {
  local n=$1 h d="$TEST_OK_DIR/rows"
  [ -n "${YAKOGL_CHECK_RECORD-}" ] && [ -s "$ROWS/$n.keyhash" ] || return 0
  h=$(cat "$ROWS/$n.keyhash")
  mkdir -p "$d" &&
    cp "$ROWS/$n.out" "$d/$h.log.tmp.$BASHPID" && mv "$d/$h.log.tmp.$BASHPID" "$d/$h.log" &&
    echo "$YAKOGL_CHECK_RECORD" > "$d/$h.tmp.$BASHPID" && mv "$d/$h.tmp.$BASHPID" "$d/$h"
}

# tree_listing [<pathspec>...]: the tracked files under the pathspecs as git
# has them (mode, blob id, path), then each file changed or added (and not
# ignored) in the working tree, by its content, or `deleted`. No pathspec:
# the whole tree (test_tree_key, tools/gate/tests.sh).
tree_listing() {
  local p changed
  git ls-files -s -- "$@" || return 1
  changed=$(git ls-files -m -- "$@" && git ls-files -o --exclude-standard -- "$@") || return 1
  printf '%s\n' "$changed" | sort -u | while IFS= read -r p; do
    [ -n "$p" ] || continue
    if [ -f "$p" ]; then echo "worktree $(git hash-object -- "$p") $p"; else echo "worktree deleted $p"; fi
  done
}
# key_tree <pathspec>...: one line for the files under the pathspecs. The
# listing is made first, so a git that fails is a key not made, never the
# hash of half a listing.
key_tree() {
  local l
  l=$(tree_listing "$@") || return 1
  echo "tree $* $(printf '%s\n' "$l" | sha256sum | cut -c1-64)"
}
# key_file <path>: a file outside git (a generated table), by content.
key_file() {
  if [ -f "$1" ]; then echo "file $1 $(sha256sum < "$1" | cut -c1-64)"; else echo "file $1 absent"; fi
}
# key_table <path>: a precompiled table by content, the commit in its mark
# masked. yakogl-precompile writes `commit=<hex>[+dirty]` into the table's
# header and its SHC_PRECOMPILED_TOOLCHAIN strings, so the bytes change with
# every commit; the rows that read the tables count symbol names in the
# archives (14mesa_reference, SHC_BLOB_TABLE, ...), which the mark's text
# cannot hold. Without the mask the key could never match across commits.
key_table() {
  if [ -f "$1" ]; then
    echo "table $1 $(sed -E 's/commit=[0-9a-f]+(\+dirty)?/commit=<mark>/g' "$1" | sha256sum | cut -c1-64)"
  else
    echo "table $1 absent"
  fi
}
# key_exe <what> <path>: a program a row runs or a library it reads, by its
# bytes. A path that is not a file is an error: the key is not made.
key_exe() {
  [ -f "$2" ] || { echo "$1: $2 is not a file" >&2; return 1; }
  echo "$1 $(sha256sum < "$2" | cut -c1-64)"
}
# key_program <what> <path>: a program by its bytes and those of every shared
# library it loads (ldd): glslangValidator is a small front end to
# libglslang.so, and pco_shc loads libSPIRV-Tools.so, so a library upgrade
# changes what they make while the program's own bytes stay.
key_program() {
  local lib
  key_exe "$1" "$2" || return 1
  ldd "$2" 2>/dev/null | sed -nE 's/.*=> (\/[^ ]+) .*/\1/p' | sort -u | while read -r lib; do
    key_exe "  library" "$lib" | sed "s|^  library|  library $lib|"
  done
}
# The Rust and C toolchains and what configures them: rustc and cargo,
# the host C compiler and clang (build.rs compiles C), nm (the artefact rows
# read archives with it), every cargo configuration file cargo reads from
# here (rustc-wrapper, [env]), and the variables cargo, rustc and the cc
# crate read.
key_toolchain() {
  local d f
  rustc -vV || return 1
  cargo -V || return 1
  echo "cc: $(cc --version 2>/dev/null | head -1)"
  echo "clang: $(clang --version 2>/dev/null | head -1)"
  echo "nm: $(nm --version 2>/dev/null | head -1)"
  d=$PWD
  while :; do
    for f in "$d/.cargo/config" "$d/.cargo/config.toml"; do [ -f "$f" ] && key_file "$f"; done
    [ "$d" = / ] && break
    d=$(dirname "$d")
  done
  for f in "${CARGO_HOME:-$HOME/.cargo}/config" "${CARGO_HOME:-$HOME/.cargo}/config.toml"; do
    [ -f "$f" ] && key_file "$f"
  done
  env | grep -E '^(RUSTFLAGS|RUSTDOCFLAGS|RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|RUSTUP_TOOLCHAIN|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_[A-Z_]+|CARGO_PROFILE_[A-Z0-9_]+|CARGO_TARGET_[A-Z0-9_]+_(LINKER|RUSTFLAGS|RUNNER)|CC|CC_[A-Za-z0-9_-]+|CFLAGS|CFLAGS_[A-Za-z0-9_-]+|TARGET_CC|TARGET_CFLAGS|HOST_CC|HOST_CFLAGS|AR|AR_[A-Za-z0-9_-]+|CROSS_COMPILE)=' |
    # the compiler slots' wrapper stands for the caller's wrapper, or none
    sed "\#^RUSTC_WRAPPER=$PWD/tools/check_rustc_slot.py\$#{s##RUSTC_WRAPPER=${YAKOGL_CHECK_INNER_WRAPPER-}#;/^RUSTC_WRAPPER=\$/d}" | sort
}
# The Python interpreter and what changes what it imports.
key_python() {
  echo "python: $(python3 -VV 2>&1)"
  env | grep -E '^(PYTHONPATH|PYTHONHOME|PYTHONSAFEPATH)=' | sort
}
# key_python_row <pathspec>...: a Python check that reads only the files
# named (measured with strace for each row that uses it).
key_python_row() {
  key_python && key_tree "$@"
}

# key_host_cc_row <pathspec>...: a host C check: the compiler and the files.
key_host_cc_row() {
  echo "cc: $(${CC:-cc} --version 2>/dev/null | head -1)"
  key_tree "$@"
}
# key_host_cc_python_row <pathspec>...: a host check that compiles C and runs
# Python: the compiler, the interpreter and the files.
key_host_cc_python_row() {
  key_host_cc_row "$@" && key_python
}
# key_perf_page_row <pathspec>...: the glmark2 PERF page row: the toolchain
# (cc packs, cargo builds yakogl-tools), the named files and the tool's crate.
key_perf_page_row() {
  key_toolchain && key_tree "$@" tools/yakogl-tools Cargo.toml Cargo.lock
}
# The input key of the table proofs (tools/precompile/prove.sh FEATURES, the
# rows in its header): the tool and the library's rlib it builds and runs
# (their bytes hold everything they were compiled from), the toolchain
# (rustc compiles the table against the rlib), and what the tool reads at
# run time, measured with strace: the list and its sources (tools/shaders),
# the pinned counts (tests/fixtures/precompile_counts/) and the refused
# steps (tests/fixtures/precompile_*). Not in the key: the
# commit and the work tree's state, which the tool writes into the table as
# its mark. `--verify` does compare marks, but the two it compares are made
# by the same row from the same checkout, so the commit's value cannot
# change the verdict; a checkout that changes during the row can, which is
# why the rows that edit the checkout run alone (`uses w:tree`).
key_prove() {
  local out tool rlib
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    echo "artefacts of $1: not built (YAKOGL_CHECK_INPUT_KEYS)"
  else
    out=$(tools/precompile/prove.sh --artefacts "$1") || return 1
    read -r tool rlib <<< "$out"
    key_program tool "$tool" && key_exe rlib "$rlib" || return 1
  fi
  key_toolchain && key_tree tools/precompile/prove.sh tools/shaders tests/fixtures/precompile_counts \
    ':(glob)tests/fixtures/precompile_*'
}
# The input key of the Mesa table (tools/gate/rows/pvr-mesa-table.sh): the
# yakogl-tools binary tools/glsl2usc.sh runs (`cargo run`, so its bytes),
# pco_shc and glslang (their bytes), the variables the tool reads, and the
# files it reads, measured with strace: glsl2usc.sh, the list and its
# sources (tools/shaders) and the committed table it is compared with. Not
# in the key: GLSL2USC_CACHE, a memo of pco_shc's output whose entries are
# keyed by the text, the stage, the variant, the tools' ids and the options
# (cache_key_material in tools/yakogl-tools/src/glsl2usc.rs), so an entry
# is what pco_shc makes.
key_mesa_table() {
  local exe glslang
  if [ -n "${YAKOGL_CHECK_INPUT_KEYS-}" ]; then
    echo "yakogl-tools: not built (YAKOGL_CHECK_INPUT_KEYS)"
  elif [ -n "${YAKOGL_TOOLS-}" ]; then
    key_program yakogl-tools "$YAKOGL_TOOLS" || return 1
  else
    exe=$(cargo build -q -p yakogl-tools --message-format=json | python3 -c '
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "yakogl-tools" and m.get("executable"):
        print(m["executable"])') || return 1
    key_program yakogl-tools "$exe" || return 1
  fi
  key_program pco_shc "${PCO_SHC-}" || return 1
  glslang=$(command -v "${GLSLANG:-glslangValidator}") && key_program glslang "$glslang" || return 1
  env | grep -E '^(PCO_DEBUG|GLSL2USC_OPT|GLSL2USC_UNROLL|GLSL2USC_KEEP|YAKOGL_TOOLS_ROOT)=' | sort
  key_tree tools/glsl2usc.sh tools/shaders tests/reference/blobs.rs
}
# The input key of the load shader's row (tools/gate/rows/pvr-spm-load.sh):
# the capture_spm_load it runs (its bytes; the script names it), the
# generator and the committed shader.
key_spm_load() {
  local cap
  cap=$(tools/gate/rows/pvr-spm-load.sh --capture) || return 1
  key_program capture_spm_load "$cap" || return 1
  key_tree tools/pco_shc/gen_spm_load.py tools/pco_shc/spm_load
}
