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
gc_debug_set_narrow_la gc_debug_set_rt128_probe gc_debug_set_tiled_chain gc_debug_set_tiled_rt gc_debug_set_tiled_sample gc_debug_tiled_chain gc_debug_tiled_rt gc_debug_tiled_sample gc_debug_ts_probe gc_kick_diff_after_fence gc_kick_diff_arm_target gc_kick_diff_enable gc_kick_diff_stats"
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
  declare -f artefact_worker check_no_mesa_reference
  echo "quick $QUICK; knobs $KNOB_VIVANTE_SYMBOLS / $KNOB_POWERVR_SYMBOLS / $KNOB_V3D_SYMBOLS (product $KNOB_V3D_PRODUCT)"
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


# No Mesa reference in a product artefact. The Mesa-built tables
# (tests/reference/, `shaderc::mesa_reference`) are host-test material; the
# one product build that may link them is a measurement image that asks for
# them as its table (`mesa-reference-table`: Kconfig YAKOGL_SHADERC_OFFLINE,
# the C builds' SHADERC offline). This builds the archive an image links
# (yakogl-capi, release, as capi/yakogl_capi.cmake does) for the product
# configurations and counts the reference's symbols in it: the modules
# (`14mesa_reference`; the internal programs' `13mesa_internal` and
# `17mesa_clear_shader`; v0 mangling) and the two tables. The control is the
# same command on a measurement build, which must find them. Every OSAL,
# every GPU, the in-process compiler with and without `no-shader-table`, on
# the image target; the host target once (osal-linux). --quick builds the
# control and the AM62P image only; the full matrix (20 archives and two controls) took 863 s here.
# mesa_reference_symbols <target|host> <features> <target dir>: build the
# archive into that cargo target directory and count the reference's symbols.
mesa_reference_symbols() {
  local target="$1" features="$2" dir="$3" lib table=""
  case "$features" in
  *precompiled-shaders*gpu-vivante* | *gpu-vivante*precompiled-shaders*)
    table="$PWD/build/precompiled/check-gc7000.rs" ;;
  *precompiled-shaders*) table="$PWD/build/precompiled/check-powervr.rs" ;;
  esac
  if [ "$target" = host ]; then
    lib=$([ -z "$table" ] || export YAKOGL_PRECOMPILED_TABLE="$table"
      release_artifact yakogl_capi .a -q -p yakogl-capi --release --no-default-features \
        --features "$features" --target-dir "$dir") || return 1
  else
    lib=$([ -z "$table" ] || export YAKOGL_PRECOMPILED_TABLE="$table"
      release_artifact yakogl_capi .a -q -p yakogl-capi --release --target "$target" \
        --no-default-features --features "$features" --target-dir "$dir") || return 1
  fi
  dep_info_within "$(artifact_dep_info "$lib")" || return 1
  nm "$lib" 2>/dev/null |
    grep -cE '14mesa_reference|13mesa_internal|17mesa_clear_shader|SHC_BLOB_TABLE|SHC_SOURCE_TABLE' || true
}

# The row builds 26 archives (3 with --quick), each a release build with
# `lto = true` and `codegen-units = 1`, so one core each, and cargo's lock
# runs builds in one target directory one at a time: 731 s on runner A in the
# CI run of 5503e1c4 (38148174637) after a change to src/. So the archives
# are built in YAKOGL_CHECK_ARTEFACT_JOBS (default 4) target directories of
# their own at once, <target>/check-artefact/<k>, each archive in the
# directory of its place in the list modulo that count, so a directory
# builds the same configurations every run and stays warm. Measured
# 2026-10-12 without a compiler cache: one archive 39 s cold; two at once in
# two directories 51 s.
# artefact_worker <k> <jobs> <dir> <out> <entry>...: the entries at k, k+jobs, ...
artefact_worker() {
  local k=$1 jobs=$2 dir=$3 out=$4 i=0 e n
  shift 4
  for e in "$@"; do
    if [ $((i % jobs)) -eq "$k" ]; then
      if n=$(mesa_reference_symbols "$(cut -d' ' -f2 <<< "$e")" "$(cut -d' ' -f3 <<< "$e")" "$dir/$k"); then
        echo "$i $n" >> "$out"
      else
        echo "$i failed" >> "$out"
      fi
    fi
    i=$((i + 1))
  done
}

check_no_mesa_reference() {
  local t=aarch64-unknown-none jobs=${YAKOGL_CHECK_ARTEFACT_JOBS:-4} dir out entries=() i k n e
  if ! rustup target list --installed 2>/dev/null | grep -qx "$t"; then
    echo "$t is not installed (rustup target add $t): the image archives were NOT built"
    return 1
  fi
  # "<control|product> <target> <features>", the controls first
  entries=("control $t osal-zephyr,gpu-powervr,mesa-reference-table")
  [ "$QUICK" -eq 1 ] || entries+=("control $t osal-zephyr,gpu-vivante,mesa-reference-table")
  if [ "$QUICK" -eq 1 ]; then
    entries+=("product $t osal-zephyr,gpu-powervr,shaderc-online,no-shader-table"
      "product $t osal-zephyr,gpu-powervr,precompiled-shaders")
  else
    for osal in zephyr baremetal linux; do
      for gpu in powervr vivante v3d; do
        entries+=("product $t osal-$osal,gpu-$gpu,shaderc-online,no-shader-table"
          "product $t osal-$osal,gpu-$gpu,shaderc-online")
      done
    done
    entries+=("product host osal-linux,gpu-powervr,shaderc-online" "product host osal-linux,gpu-vivante,shaderc-online")
    # the precompiled shaders, alone and in front of the compiler
    for gpu in powervr vivante; do
      entries+=("product $t osal-zephyr,gpu-$gpu,precompiled-shaders"
        "product $t osal-zephyr,gpu-$gpu,shaderc-online,no-shader-table,precompiled-shaders")
    done
  fi
  dir=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')/check-artefact || return 1
  row_private "$dir"
  out=$(mktemp "${TMPDIR:-/tmp}/check-artefact.XXXXXX") || return 1
  # No more workers than the compilers' memory holds of their largest
  # compiler, the archive's own (tools/check_rustc_slot.py, class
  # `archive`: the whole library's code generation under `lto = true`), so
  # more would wait.
  local fit
  [ "$JS_OWN" -eq 0 ] || fit=$(tools/check_rustc_slot.py --fit archive) || return 1
  [ "$JS_OWN" -eq 0 ] || [ "$jobs" -le "$fit" ] || jobs=$fit
  for ((k = 0; k < jobs; k++)); do
    artefact_worker "$k" "$jobs" "$dir" "$out" "${entries[@]}" &
  done
  wait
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
      echo "control ${e##* }: $n reference symbols"
    elif [ "$n" -ne 0 ]; then
      echo "the product archive [${e#* }] links $n Mesa reference symbol(s)"
      return 1
    fi
  done
  echo "$(grep -c '^product' <<< "$(printf '%s\n' "${entries[@]}")") product archive(s), 0 reference symbols each, in $jobs target directories"
}


# The "no test knob in the artefact" row (the top check.rows): each GPU's
# product archive defines no symbol of its knob namespace, its test-knobs
# archive exactly the knobs (KNOB_VIVANTE_SYMBOLS, KNOB_POWERVR_SYMBOLS,
# KNOB_V3D_SYMBOLS and KNOB_V3D_PRODUCT, defined with the release archives'
# key, above).
# knob_symbols <features> <awk pattern> [<awk pattern left out>]: the
# archive's defined globals that match the first pattern and not the second
knob_symbols() {
  local lib
  lib=$(release_artifact yakogl_capi .a -p yakogl-capi --release --no-default-features --features "$1") || return 1
  dep_info_within "$(artifact_dep_info "$lib")" || return 1
  nm --defined-only -g "$lib" 2>/dev/null |
    awk -v pat="$2" -v skip="${3:-^\$}" 'NF == 3 && $3 ~ pat && $3 !~ skip { print $3 }' | sort -u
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

# The gl_test runner's symbols are in both GPUs' patterns: neither archive
# here is built with `gl-test-runner`, so the expected sets hold none.
check_knobs_absent() {
  knob_sets vivante '^(gc_(debug|perf|kick_diff)_|gl_test_)' "$KNOB_VIVANTE_SYMBOLS" || return 1
  knob_sets powervr '^(pvr_debug_|gl_test_)' "$KNOB_POWERVR_SYMBOLS" || return 1
  knob_sets v3d '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
  knob_sets v3d71 '^(v3d_debug_|gl_test_)' "$KNOB_V3D_SYMBOLS" "$KNOB_V3D_PRODUCT" || return 1
}
