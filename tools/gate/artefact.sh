# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The three rows that read the release archives: no shader table, no
# Mesa reference and no test knob in the artefact, with the build of the
# archives they share and its input key. A part of tools/check.sh, loaded
# among its rows.

# The three rows that read the release archives ("no table in the
# artefact", "no Mesa reference in the artefact" and "no test knob in the
# artefact", declared in the top check.rows) and the functions they run.
#
# The input key of the three rows that build release archives and read them
# (no table, no Mesa reference, no test knob): the toolchain, the installed
# targets, the files the builds read, the precompiled tables (by content:
# they live in build/), and the text of the functions the rows run. The
# files are what cargo's dep-info for these archives lists (Rust sources,
# the `#[path]` modules in tests/reference/ and driver/rust/, build.rs and
# the C it compiles from driver/ and third_party/), the manifests and the
# lock file, and what makes the tier tables when a row has to
# (tools/precompile, tools/shaders). Each build checks its dep-info against
# this list (dep_info_within), so a new input outside it fails the row
# instead of leaving the key blind to it.
# The test knobs the "no test knob" row requires of each GPU's test-knobs
# archive (check_knobs_absent, below); here because that row's key holds
# them.
KNOB_VIVANTE_SYMBOLS="gc_debug_chain_open_kick gc_debug_depth_dump gc_debug_depth_tpu gc_debug_flip_experiment gc_debug_msaa gc_debug_msaa_scratch gc_debug_msaa_scratch_map
gc_debug_msaa_scratch_zero gc_debug_narrow_la gc_debug_set_chain_open_kick gc_debug_set_colorout_t1 gc_debug_set_depth_tpu gc_debug_set_draw_targets gc_debug_set_flip_experiment gc_debug_set_lane_z_literals gc_debug_set_msaa
gc_debug_set_narrow_la gc_debug_set_tiled_chain gc_debug_set_tiled_rt gc_debug_set_tiled_sample gc_debug_set_vs_out_quarter gc_debug_tiled_chain gc_debug_tiled_rt gc_debug_tiled_sample gc_debug_ts_probe gc_debug_vs_halti5_unk008a0 gc_kick_diff_after_fence gc_kick_diff_arm_target gc_kick_diff_enable gc_kick_diff_stats"
KNOB_POWERVR_SYMBOLS="pvr_debug_narrow_la pvr_debug_set_draw_targets pvr_debug_set_narrow_la pvr_debug_set_split_zs pvr_debug_split_zs"
# The V3D's v3d_debug_msaa and v3d_debug_set_msaa are product code (the
# EGL 4x config switch, src/v3d/backend.rs), in both archives: the row
# leaves them out (KNOB_V3D_PRODUCT) and requires the rest of the namespace.
KNOB_V3D_SYMBOLS="v3d_debug_set_draw_targets"
KNOB_V3D_PRODUCT='^v3d_debug_(set_)?msaa$'
RELEASE_KEY_PATHS=(Cargo.toml Cargo.lock ':(glob)**/Cargo.toml' build.rs src capi include tests/reference
  driver/rust/src/errno_numbers.rs driver/compat driver/src/pvr/generated third_party/mesa-26.2.1
  tools/precompile tools/shaders tools/yakogl-tools/src/shc_print.rs)
key_release_archives() {
  key_toolchain || return 1
  echo "targets: $(rustup target list --installed 2>/dev/null | tr '\n' ' ')"
  key_tree "${RELEASE_KEY_PATHS[@]}" || return 1
  key_table build/precompiled/check-powervr.rs
  key_table build/precompiled/check-gc7000.rs
  declare -f table_symbols mesa_reference_symbols knob_symbols knob_sets dep_info_within release_artifact artifact_dep_info
  declare -f artefact_worker check_no_mesa_reference artefact_target artefact_dir closure_archive artefact_read
  declare -f mesa_entries knob_closures check_knobs_absent artefact_pool knob_archives
  echo "quick $QUICK; image target $ARTEFACT_TARGET; knobs $KNOB_VIVANTE_SYMBOLS / $KNOB_POWERVR_SYMBOLS / $KNOB_V3D_SYMBOLS (product $KNOB_V3D_PRODUCT)"
}

# dep_info_within <file.d>: every input cargo's dep-info lists for an archive
# is under RELEASE_KEY_PATHS, generated in the target directory, a
# precompiled table under build/precompiled (its content is in the key), or
# a registry crate's or the toolchain's (Cargo.lock and the toolchain line
# pin those). Any other input is named on stderr and fails the row.
dep_info_within() {
  local target
  target=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') || return 1
  python3 - "$1" "$PWD" "$target" "${CARGO_HOME:-$HOME/.cargo}" "$(rustc --print sysroot)" \
    "${RELEASE_KEY_PATHS[@]}" <<'PY' >&2
import fnmatch, os, re, sys
dfile, root, target, cargo_home, sysroot, *specs = sys.argv[1:]
try:
    text = open(dfile).read()
except OSError as e:
    sys.exit("dep_info_within: no dep-info: %s" % e)
deps = []
for line in text.splitlines():
    _, sep, rest = line.partition(": ")
    if sep:
        deps += [d.replace("\\ ", " ") for d in re.split(r"(?<!\\) ", rest) if d]
def keyed(rel):
    for s in specs:
        if s.startswith(":(glob)"):
            if fnmatch.fnmatch(rel, s[len(":(glob)"):].replace("**/", "*/")):
                return True
        elif rel == s or rel.startswith(s.rstrip("/") + "/"):
            return True
    return False
outside = []
for d in deps:
    p = os.path.realpath(d)
    if p.startswith(os.path.realpath(target) + "/"):
        continue
    if p.startswith(root + "/"):
        rel = p[len(root) + 1:]
        if keyed(rel) or rel.startswith("build/precompiled/"):
            continue
    elif any(p.startswith(os.path.realpath(x) + "/") for x in (cargo_home + "/registry", cargo_home + "/git", sysroot)):
        continue
    outside.append(d)
if not deps:
    sys.exit("dep_info_within: %s lists no input" % dfile)
if outside:
    print("dep_info_within: %s reads inputs the row's key does not hold (RELEASE_KEY_PATHS):" % dfile)
    for d in outside:
        print("  " + d)
    sys.exit(1)
PY
}

# release_artifact <crate> <suffix> <cargo build args...>: build, then print
# the path cargo reports for <crate>'s artifact ending in <suffix> (.rlib, .a)
# in its `compiler-artifact` message. Newer cargo no longer fills
# <target>/release/lib<crate>.<ext>, so the path is read from cargo's own
# output; the dep-info is the `.d` beside it under the same stem
# (artifact_dep_info). The build's own output is discarded.
release_artifact() {
  local crate="$1" suffix="$2" msgs
  shift 2
  msgs=$(cargo build "$@" --message-format=json-render-diagnostics 2>/dev/null) || return 1
  python3 -c '
import json, sys
crate, suffix = sys.argv[1:]
found = None
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m["target"]["name"] == crate:
        for f in m.get("filenames", []):
            if f.endswith(suffix):
                found = f
if not found:
    sys.exit("release_artifact: no %s artifact of %s in cargo output" % (suffix, crate))
print(found)
' "$crate" "$suffix" <<<"$msgs"
}

# artifact_dep_info <artifact>: its dep-info, in the artifact's directory under
# the same stem. cargo names it lib<crate>.d beside an artifact it copied to
# <target>/release (the staticlib; the rlib too on nightly-2026-10-16) and
# <crate>-<hash>.d, without the lib, beside one it leaves in
# <target>/release/build/<crate>/<hash>/out (the rlib on nightly-2026-11-04).
artifact_dep_info() {
  local stem="${1%.*}" b
  b="${stem##*/}"
  if [ -f "$stem.d" ]; then
    echo "$stem.d"
  else
    echo "${stem%/*}/${b#lib}.d"
  fi
}

# table_symbols <features>: how many of the precompiled table's symbols the
# release build of those features links, counted in yakogl-shaderc's rlib,
# the crate the table is compiled into.
table_symbols() {
  local rlib n
  rlib=$(release_artifact yakogl_shaderc .rlib --release --no-default-features --features "$1") || return 1
  dep_info_within "$(artifact_dep_info "$rlib")" || return 1
  n=$(nm --defined-only "$rlib" 2>/dev/null | grep -cE '14mesa_reference|SHC_BLOB_TABLE' || true)
  # The release profile is `lto = true`, and cargo may then build the rlib's
  # object as LLVM bitcode alone, which an nm without the LLVM plugin (GNU
  # binutils 2.46 here, 2026-10-08) reads as "no symbols" -- not one symbol
  # in the whole archive. The table's names are still in its bytes, so they
  # are counted there instead; the control arm keeps this honest (3 with the
  # table, 0 without, measured).
  if [ "$n" -eq 0 ] && ! nm --defined-only "$rlib" 2>/dev/null | grep -qE ' [TtDdRrBb] '; then
    n=$(grep -c -a -E '14mesa_reference|SHC_BLOB_TABLE' "$rlib" || true)
  fi
  echo "$n"
}

check_table_absent() {
  local with without
  with=$(table_symbols "host-test,gpu-vivante,shaderc-online") || return 1
  without=$(table_symbols "host-test,gpu-vivante,shaderc-online,no-shader-table") || return 1
  if [ "$with" -eq 0 ]; then
    echo "the control found no table symbols with the table compiled in ($with):"
    echo "the pattern no longer matches, so the 'without' count means nothing"
    return 1
  fi
  if [ "$without" -ne 0 ]; then
    echo "no-shader-table still links $without table symbol(s)"
    return 1
  fi
  echo "table symbols: $with with the table, $without without"
}



# The archives of the "no Mesa reference" and "no test knob" rows. Both read
# the archive an image links (yakogl-capi, release, on the image target, as
# capi/yakogl_capi.cmake does), each a release build with `lto = true` and
# `codegen-units = 1`, so one core each. What either row looks for is decided
# by the feature closure alone, so each distinct closure is built once and
# both rows read the same archive:
# - the Mesa reference is compiled under `cfg(mesa_reference)`, which
#   src/shaderc/mesa_reference_cfg.rs sets from the features alone
#   (mesa-reference-table, or host-test without no-shader-table on a GPU
#   that has a reference), and the knobs are behind `test-knobs`;
# - `cargo tree -e features` of yakogl-capi with each OSAL, GPU
#   (powervr, vivante, v3d) and table switch, on the image target and the
#   host: no OSAL enables mesa-reference-table, test-knobs or host-test in
#   any package, and with the osal-* feature itself left out the closures of
#   the three OSALs (and of the host's osal-linux) are the same. The one
#   code an OSAL adds (osal-linux: the PowerVR switch's getenv,
#   src/shaderc/mod.rs; each OSAL's ops table, src/core/osal/mod.rs) is
#   neither. So the closures are built with osal-zephyr, the image's OSAL.
# Each closure has a cargo target directory of its own,
# <target>/check-artefact/<features, commas as +>, which is its cache: the
# row that comes second finds the archive fresh (cargo's own check, about a
# second) instead of building it again, and two rows that reach one closure
# at once wait on cargo's lock of that directory. Each archive's build time
# is written to the row's log.
ARTEFACT_TARGET=aarch64-unknown-none

# artefact_target: the image target is installed, or the row says so.
artefact_target() {
  rustup target list --installed 2>/dev/null | grep -qx "$ARTEFACT_TARGET" && return 0
  echo "$ARTEFACT_TARGET is not installed (rustup target add $ARTEFACT_TARGET): the image archives were NOT built"
  return 1
}

# artefact_dir <features>: the closure's target directory.
artefact_dir() {
  local base
  base=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])') || return 1
  echo "$base/check-artefact/${1//,/+}"
}

# closure_archive <features>: build the closure's archive in its own target
# directory (fresh when the other row built it), check its dep-info, print its
# path. The build time goes to stderr, the row's log.
closure_archive() {
  local features="$1" dir lib table="" t0
  dir=$(artefact_dir "$features") || return 1
  case "$features" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    table="$PWD/build/precompiled/check-gc7000.rs" ;;
  *precompiled-shaders*) table="$PWD/build/precompiled/check-powervr.rs" ;;
  esac
  t0=$(date +%s)
  if ! lib=$([ -z "$table" ] || export YAKOGL_PRECOMPILED_TABLE="$table"
    release_artifact yakogl_capi .a -q -p yakogl-capi --release --target "$ARTEFACT_TARGET" \
      --no-default-features --features "$features" --target-dir "$dir"); then
    echo "archive [$features]: the build failed after $(($(date +%s) - t0)) s" >&2
    return 1
  fi
  echo "archive [$features]: $(($(date +%s) - t0)) s" >&2
  dep_info_within "$(artifact_dep_info "$lib")" || return 1
  echo "$lib"
}

# artefact_read <mesa|knob> <features>: the row has read the closure's
# archive. A directory only this row reads is the row's own (row_private).
# One both rows read is listed by the row that reads it second, which knows
# it is second by the other row's mark in the run's row directory: each row
# marks before it looks, so at least one of two rows that finish at once
# lists it, and neither can before both have read it.
artefact_read() {
  local row="$1" features="$2" dir other m
  dir=$(artefact_dir "$features") || return 1
  if [ "$row" = mesa ]; then
    other=knob
    knob_closures | grep -qxF -- "$features" || { row_private "$dir"; return 0; }
  else
    other=mesa
    mesa_entries | cut -d' ' -f2- | grep -qxF -- "$features" || { row_private "$dir"; return 0; }
  fi
  [ -n "${ROW_SEQ-}" ] && [ -n "${ROWS_ABS-}" ] || return 0
  m="$ROWS_ABS/artefact.${features//,/+}"
  : > "$m.$row"
  [ ! -e "$m.$other" ] || row_private "$dir"
}

# No Mesa reference in a product artefact. The Mesa-built tables
# (tests/reference/, `shaderc::mesa_reference`) are host-test material; the
# one product build that may link them is a measurement image that asks for
# them as its table (`mesa-reference-table`: Kconfig YAKOGL_SHADERC_OFFLINE,
# the C builds' SHADERC offline). This counts the reference's symbols in the
# product closures' archives: the modules (`14mesa_reference`; the internal
# programs' `13mesa_internal` and `17mesa_clear_shader`; v0 mangling) and the
# two tables. The control is the same command on a measurement build, which
# must find them.
# mesa_entries: "<control|product> <features>", the controls first. Every
# GPU, the in-process compiler with and without `no-shader-table`, and the
# precompiled shaders alone and in front of the compiler. --quick builds the
# PowerVR control and the AM62P image only.
mesa_entries() {
  local gpu
  echo "control osal-zephyr,gpu-powervr,mesa-reference-table"
  if [ "${QUICK:-0}" -eq 1 ]; then
    echo "product osal-zephyr,gpu-powervr,shaderc-online,no-shader-table"
    echo "product osal-zephyr,gpu-powervr,precompiled-shaders"
    return 0
  fi
  echo "control osal-zephyr,gpu-vivante,mesa-reference-table"
  for gpu in powervr vivante v3d; do
    echo "product osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table"
    echo "product osal-zephyr,gpu-$gpu,shaderc-online"
  done
  for gpu in powervr vivante; do
    echo "product osal-zephyr,gpu-$gpu,precompiled-shaders"
    echo "product osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table,precompiled-shaders"
  done
}

# mesa_reference_symbols <features>: build the closure's archive (or find it
# fresh) and count the reference's symbols in it.
mesa_reference_symbols() {
  local lib n
  lib=$(closure_archive "$1") || return 1
  n=$(nm "$lib" 2>/dev/null |
    grep -cE '14mesa_reference|13mesa_internal|17mesa_clear_shader|SHC_BLOB_TABLE|SHC_SOURCE_TABLE' || true)
  artefact_read mesa "$1" || return 1
  echo "$n"
}

# The archives are built YAKOGL_CHECK_ARTEFACT_JOBS (default 4) at once, each
# in its closure's own target directory, so cargo's lock of one directory
# does not hold the others. Measured 2026-10-12 without a compiler cache: one
# archive 39 s cold; two at once in two directories 51 s. Both rows build
# through this pool: the knob row built its 8 archives one after another
# until 2026-12-25 (2476 s in nightly run 51819406986, the gate's slowest
# row), while the reference row ran them 4 at once.
# artefact_worker <fn> <k> <jobs> <out> <entry>...: `<fn> <features>` for
# the entries ("<label> <features>") at k, k+jobs, ...; "<index> <its
# output>" or "<index> failed" to <out>.
artefact_worker() {
  local fn=$1 k=$2 jobs=$3 out=$4 i=0 e n
  shift 4
  for e in "$@"; do
    if [ $((i % jobs)) -eq "$k" ]; then
      if n=$("$fn" "${e#* }"); then
        echo "$i $n" >> "$out"
      else
        echo "$i failed" >> "$out"
      fi
    fi
    i=$((i + 1))
  done
}

# artefact_pool <fn> <out> <entry>...: artefact_worker's workers, as many as
# YAKOGL_CHECK_ARTEFACT_JOBS and no more than the compilers' memory holds of
# their largest compiler, the archive's own (tools/check_rustc_slot.py, class
# `archive`: the whole library's code generation under `lto = true`), so
# more would wait. Prints how many ran at once.
artefact_pool() {
  local fn=$1 out=$2 jobs=${YAKOGL_CHECK_ARTEFACT_JOBS:-4} fit k
  shift 2
  [ "${JS_OWN:-0}" -eq 0 ] || fit=$(tools/check_rustc_slot.py --fit archive) || return 1
  [ "${JS_OWN:-0}" -eq 0 ] || [ "$jobs" -le "$fit" ] || jobs=$fit
  for ((k = 0; k < jobs; k++)); do
    artefact_worker "$fn" "$k" "$jobs" "$out" "$@" &
  done
  wait
  echo "$jobs"
}

check_no_mesa_reference() {
  local jobs out entries=() i n e
  artefact_target || return 1
  mapfile -t entries < <(mesa_entries)
  out=$(mktemp "${TMPDIR:-/tmp}/check-artefact.XXXXXX") || return 1
  jobs=$(artefact_pool mesa_reference_symbols "$out" "${entries[@]}") || { rm -f "$out"; return 1; }
  # Judged in the list's order, every entry: a result missing is a failure.
  local -A result=()
  while read -r i n; do result[$i]=$n; done < "$out"
  rm -f "$out"
  for ((i = 0; i < ${#entries[@]}; i++)); do
    e=${entries[i]}
    n=${result[$i]-missing}
    case "$n" in
    failed | missing) echo "the ${e%% *} build [${e#* }] failed ($n)"; return 1 ;;
    esac
    if [ "${e%% *}" = control ]; then
      if [ "$n" -eq 0 ]; then
        echo "the control [${e#* }] links no reference symbol: the pattern no longer matches, so 0 below means nothing"
        return 1
      fi
      echo "control ${e#* }: $n reference symbols"
    elif [ "$n" -ne 0 ]; then
      echo "the product archive [${e#* }] links $n Mesa reference symbol(s)"
      return 1
    fi
  done
  echo "$(grep -c '^product' <<< "$(printf '%s\n' "${entries[@]}")") product archive(s), 0 reference symbols each, $jobs at once"
}


# The "no test knob in the artefact" row (the top check.rows): each GPU's
# product archive defines no symbol of its knob namespace, its test-knobs
# archive exactly the knobs (KNOB_VIVANTE_SYMBOLS, KNOB_POWERVR_SYMBOLS,
# KNOB_V3D_SYMBOLS and KNOB_V3D_PRODUCT, defined with the release archives'
# key, above). The product archives are the "no Mesa reference" row's
# closures with no table (the V3D 7.1's is this row's own).
# knob_closures: the closures this row reads, a product and a test-knobs
# archive per GPU.
knob_closures() {
  local gpu
  for gpu in vivante powervr v3d v3d71; do
    echo "osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table"
    echo "osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table,test-knobs"
  done
}

# knob_symbols <features> <awk pattern> [<awk pattern left out>]: the
# archive's defined globals that match the first pattern and not the second
knob_symbols() {
  local lib syms
  lib=$(closure_archive "$1") || return 1
  syms=$(nm --defined-only -g "$lib" 2>/dev/null |
    awk -v pat="$2" -v skip="${3:-^\$}" 'NF == 3 && $3 ~ pat && $3 !~ skip { print $3 }' | sort -u)
  artefact_read knob "$1" || return 1
  [ -z "$syms" ] || printf '%s\n' "$syms"
}

# knob_sets <gpu> <awk pattern> <knobs> [<product switches>]: the product
# archive of gpu-<gpu> defines no symbol matching the pattern, and its
# test-knobs archive exactly <knobs>; symbols matching the optional
# <product switches> pattern are product code and left out of both
knob_sets() {
  local gpu="$1" pat="$2" skip="${4:-^\$}" product knobs want_knobs
  local base="osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table"
  product=$(knob_symbols "$base" "$pat" "$skip") || return 1
  knobs=$(knob_symbols "$base,test-knobs" "$pat" "$skip") || return 1
  want_knobs=$(printf '%s\n' $3 | sort -u)
  if [ "$knobs" != "$want_knobs" ]; then
    echo "$gpu: the test-knobs archive's $pat symbols are not the expected set:"
    diff <(printf '%s\n' "$want_knobs") <(printf '%s\n' "$knobs")
    return 1
  fi
  if [ -n "$product" ]; then
    echo "$gpu: the product archive defines $pat symbols:"
    printf '%s\n' "$product"
    return 1
  fi
  echo "$gpu: $pat symbols: 0 in the product archive, $(printf '%s\n' "$knobs" | wc -l) with test-knobs"
}

# knob_archives: every closure of knob_closures built through artefact_pool
# (fresh where the reference row built it), before knob_sets reads them one
# by one: each read then finds its archive fresh (cargo's own check, about a
# second). What the row reads and requires is knob_sets', unchanged.
knob_archives() {
  local out entries=() i n jobs
  mapfile -t entries < <(knob_closures | sed 's/^/knob /')
  out=$(mktemp "${TMPDIR:-/tmp}/check-artefact.XXXXXX") || return 1
  jobs=$(artefact_pool closure_archive "$out" "${entries[@]}") || { rm -f "$out"; return 1; }
  local -A result=()
  while read -r i n; do result[$i]=$n; done < "$out"
  rm -f "$out"
  for ((i = 0; i < ${#entries[@]}; i++)); do
    n=${result[$i]-missing}
    case "$n" in
    failed | missing) echo "the knob archive [${entries[i]#* }] failed ($n)"; return 1 ;;
    esac
  done
  echo "${#entries[@]} knob archive(s) built or found fresh, $jobs at once"
}

# The gl_test runner's symbols are in both GPUs' patterns: neither archive
# here is built with `gl-test-runner`, so the expected sets hold none.
check_knobs_absent() {
  artefact_target || return 1
  knob_archives || return 1
  knob_sets vivante '^(gc_(debug|perf|kick_diff)_|gl_test_)' "$KNOB_VIVANTE_SYMBOLS" || return 1
  knob_sets powervr '^(pvr_debug_|gl_test_)' "$KNOB_POWERVR_SYMBOLS" || return 1
  knob_sets v3d '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
  knob_sets v3d71 '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
}
