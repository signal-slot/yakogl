# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The cargo of the gate: tools/check.sh's own cargo rows and a row's script
# that sources this file (`. tools/gate/cargo.sh`, from the top of the
# checkout, then `cargo_state row`) build in the same target directory for
# the same arguments.
#
# The target directories: one per build that rows can share.
#
# cargo lets one build at a time use a target directory (its lock on the
# directory, "Blocking waiting for file lock on artifact directory"), so
# while every row used the one CARGO_TARGET_DIR, one row compiled and the
# others waited, whatever the cores (issue #25313). Builds of different
# feature sets share almost nothing: each unit's hash holds its features,
# profile and target, so each set already had units of its own and only
# the lock was shared. So every cargo the `cargo` function below runs builds in
# $GATE_TARGET/set/<build>, where <build> names what decides cargo's units:
#
#   the command's kind      build (build, run, rustc), check, clippy, test
#                           (test, nextest), bench: their units differ
#   the profile             --release, --profile, or the kind's default
#   the features            --features (sorted), --no-default-features,
#                           --all-features
#   the packages            -p
#   the target              --target, and a +toolchain
#   the environment         the variables that change what is built
#                           (build_env_names), when a row set one that
#                           check.sh did not start with
#
# The name is readable, with a hash of all of it after. Rows of one build
# share its directory and its units (each feature set's test rows; a
# single-target row after its set's whole-suite row finds its binary
# built); rows of different builds never wait for each other. A cargo with
# no feature, profile, target or toolchain of its own (`cargo build -p
# yakogl-tools`, `cargo metadata`, `cargo fmt`), one given --target-dir,
# and a cargo that a row's script runs without this file use
# $GATE_TARGET itself, as before. The directories are under $GATE_TARGET, so
# the CI's build cache step and the rows that check a path is "in the target
# directory" (dep_info_within) see them; disk use stays about the same,
# because the units were per build before too (measured in issue #25313).
#
# The paths a row reads from a target directory follow: a row that reads
# another row's output names the build that made it (cargo_target, the api
# coverage rows), and a `uses` lane of a path under a target directory
# (precompile-bin, capi-debug, release) still orders its rows.
# The variables that change what cargo builds: cargo's own (the flags, the
# profiles' and targets' settings, incremental) and the cc crate's (a build
# script's C compiler and flags), and every variable a build script of the
# workspace reads (rerun-if-env-changed) or the code compiles in (env!,
# option_env!), found in the source as tools/check_scope_selftest.sh checks.
# git grep looks for the two fixed strings every match holds and grep -oE
# takes the names from those lines: git grep -E with this pattern spent
# 0.7-1.9 s and 5-6 CPU seconds over the tree at each start of check.sh,
# the fixed strings about 0.1 s, and the names are the same, in order.
build_env_names() {
  {
    printf '%s\n' RUSTFLAGS RUSTDOCFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_ENCODED_RUSTDOCFLAGS RUSTC \
      CARGO_INCREMENTAL CC CFLAGS CXX CXXFLAGS AR TARGET_CC TARGET_CFLAGS HOST_CC HOST_CFLAGS CROSS_COMPILE
    compgen -e | grep -E '^(CARGO_PROFILE_|CARGO_BUILD_|CARGO_TARGET_[A-Z0-9_]+_(RUSTFLAGS|LINKER)$|CC_|CFLAGS_|CXX_|CXXFLAGS_|AR_)'
    git grep -hF -e 'rerun-if-env-changed=' -e 'env!("' -- '*.rs' ':!third_party' |
      grep -oE 'rerun-if-env-changed=[A-Za-z0-9_]+|\b(option_)?env!\("[A-Za-z0-9_]+"' |
      sed -E 's/.*[=("]([A-Za-z0-9_]+)"?$/\1/' | grep -v '^CARGO_'
  } | sort -u
}
build_env_text() {
  local v
  for v in $BUILD_ENV_NAMES; do [ -z "${!v+x}" ] || printf '%s=%s\n' "$v" "${!v}"; done
}
# cargo_build <cargo arguments>: the name of the build's directory under
# $GATE_TARGET/set, or nothing for $GATE_TARGET itself.
cargo_build() {
  local a prev='' sub='' tc='' prof='' nd='' af='' tgt='' f env key slug class
  local -a feats=() pkgs=()
  for a in "$@"; do
    if [ -n "$prev" ]; then
      case "$prev" in
      f) feats+=(${a//,/ }) ;;
      p) pkgs+=("$a") ;;
      t) tgt=$a ;;
      P) prof=$a ;;
      esac
      prev=
      continue
    fi
    case "$a" in
    --) break ;;
    --target-dir | --target-dir=*) return 0 ;;
    +?*) [ -n "$sub" ] || tc=${a#+} ;;
    --features | -F) prev=f ;;
    --features=*) a=${a#*=} && feats+=(${a//,/ }) ;;
    -F?*) a=${a#-F} && feats+=(${a//,/ }) ;;
    --no-default-features) nd=1 ;;
    --all-features) af=1 ;;
    -p | --package) prev=p ;;
    --package=*) pkgs+=("${a#*=}") ;;
    -p?*) pkgs+=("${a#-p}") ;;
    --target) prev=t ;;
    --target=*) tgt=${a#*=} ;;
    --profile) prev=P ;;
    --profile=*) prof=${a#*=} ;;
    --release | -r) prof=release ;;
    # options that take a value, so the value is not read as the command
    --manifest-path | --message-format | --color | --config | -j | --jobs | -Z | --bin | --test | --example | \
      --bench | -E | --filterset | --test-threads | --exclude | --lockfile-path | --cargo-profile) prev=skip ;;
    -*) ;;
    *) [ -n "$sub" ] || sub=$a ;;
    esac
  done
  case "$sub" in
  build | b | run | r | rustc) class=build ;;
  check | c | fix) class=check ;;
  clippy) class=clippy ;;
  test | t | nextest) class=test ;;
  bench) class=bench ;;
  *) return 0 ;;
  esac
  env=$(build_env_text)
  [ "$env" != "$BUILD_ENV0" ] || env=
  [ "${#feats[@]}" -gt 0 ] || [ -n "$nd$af$tgt$prof$tc$env" ] || return 0
  if [ -z "$prof" ]; then
    case "$class" in test) prof=test ;; bench) prof=bench ;; *) prof=dev ;; esac
  fi
  f=$(printf '%s\n' ${feats[@]+"${feats[@]}"} | grep . | sort -u | paste -sd+)
  slug="$class-$prof"
  [ -z "$f" ] || slug="$slug-$f"
  [ -z "$nd" ] || slug="$slug-nodefault"
  [ -z "$af" ] || slug="$slug-allfeatures"
  [ "${#pkgs[@]}" -eq 0 ] || slug="$slug-p$(printf '%s\n' "${pkgs[@]}" | sort -u | paste -sd+)"
  [ -z "$tgt" ] || slug="$slug-$tgt"
  [ -z "$tc" ] || slug="$slug-$tc"
  [ -z "$env" ] || slug="$slug-env"
  key="$slug
$env"
  printf '%s-%s\n' "$(printf '%s' "$slug" | tr -c 'A-Za-z0-9._+=-' _ | cut -c1-120)" "$(printf '%s' "$key" | sha256sum | cut -c1-8)"
}
# cargo_target <cargo arguments>: the target directory that cargo with those
# arguments builds in (for a row that reads what another row built).
cargo_target() {
  local b
  b=$(cargo_build "$@")
  if [ -n "$b" ]; then echo "$GATE_TARGET/set/$b"; else echo "$GATE_TARGET"; fi
}
# cargo: every cargo check.sh itself runs, in its build's target directory.
# A caller that set a CARGO_TARGET_DIR of its own keeps it. The directory is
# noted in the row's file (n.sets), which build/check-times lists.
cargo() {
  local b
  if [ "${CARGO_TARGET_DIR-}" != "$GATE_TARGET_ENV" ]; then command cargo "$@"; return; fi
  b=$(cargo_build "$@")
  [ -z "${ROW_SEQ-}" ] || echo "${b:-.}" >> "$ROWS_ABS/$ROW_SEQ.sets"
  if [ -n "$b" ]; then
    gate_set_hold "$b"
    CARGO_TARGET_DIR="$GATE_TARGET/set/$b" command cargo "$@"
  else
    command cargo "$@"
  fi
}

# gate_set_hold <build>: this process uses $GATE_TARGET/set/<build> until it
# ends. A shared flock on $GATE_TARGET/set/.held/<build>, taken before the
# build and kept on an open descriptor, so it also covers what the process
# does with the outputs after cargo (cargo_test runs the test binaries it
# built). tools/gate/set_prune.sh removes a build directory only while it
# holds that lock exclusively, so never one in use; it waits for nothing,
# and a cargo that asks while a removal runs waits for it and then builds
# again. The file's mtime is the build's last use, the order in which
# set_prune.sh removes. A process holds each build once (GATE_SET_HELD).
declare -gA GATE_SET_HELD=()
gate_set_hold() {
  local d="$GATE_TARGET/set/.held" fd
  if [ -z "${GATE_SET_HELD[$BASHPID:$1]-}" ]; then
    mkdir -p "$d" && exec {fd}>> "$d/$1" && flock -s "$fd" || return 0
    GATE_SET_HELD[$BASHPID:$1]=$fd
  fi
  touch "$d/$1" 2>/dev/null
  return 0
}
# cargo_state [row]: the state the functions above read. GATE_TARGET is the
# gate's target directory, GATE_TARGET_ENV the CARGO_TARGET_DIR it started
# with, BUILD_ENV0 the build environment it started with. check.sh calls it
# once, at its start. A row's script calls it with `row`: BUILD_ENV0 is then
# GATE_BUILD_ENV0, which run_row exports to the row, so a script's cargo
# builds where check.sh's own cargo would; run by hand, the script's own
# environment is the start.
cargo_state() {
  GATE_TARGET=$(realpath -m -s "${CARGO_TARGET_DIR:-target}")
  GATE_TARGET_ENV=${CARGO_TARGET_DIR-}
  BUILD_ENV_NAMES=$(build_env_names)
  if [ "${1-}" = row ] && [ -n "${GATE_BUILD_ENV0+x}" ]; then
    BUILD_ENV0=$GATE_BUILD_ENV0
  else
    BUILD_ENV0=$(build_env_text)
  fi
}
