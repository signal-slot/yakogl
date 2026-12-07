#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# spm_load_check.sh [--capture]: the partial render's load shader
# (tools/pco_shc/spm_load/) regenerated with the same Mesa build's
# capture_spm_load (README.md here) and compared byte for byte
# (gen_spm_load.py capture <program> --check). The program is
# tools/cts/deps.toml's PCO_SPM_LOAD_CAPTURE (deps-env.sh prints it;
# `deps-env.sh --check` says missing on a host prepared before the entry, and
# `--build PCO_SPM_LOAD_CAPTURE` makes it beside pco_shc); without the
# variable it is looked for beside PCO_SHC: the tools/README.md form (PCO_SHC
# in the build directory, or a link into it), then the deps layout's tree at
# <PCO_SHC's directory>.src. With a PCO_SHC and no program (a host prepared
# before the entry) the row is a gap naming the build (exit 77), never a
# pass; without PCO_SHC the row's block makes it a gap. --capture prints the
# program's path (tools/check.sh's input key of the row, key_spm_load).
set -u
cd "$(dirname "$0")/../.." || exit 2
spm_load_capture() {
  local p
  for p in "${PCO_SPM_LOAD_CAPTURE-}" \
           "$(dirname "$(readlink -f "${PCO_SHC-}")")/capture_spm_load" \
           "$(dirname "${PCO_SHC-}").src/mesa-26.2.1/build/src/imagination/vulkan/capture_spm_load"; do
    if [ -n "$p" ] && [ -x "$p" ]; then echo "$p"; return 0; fi
  done
  return 1
}
if ! cap=$(spm_load_capture); then
  echo "tools/pco_shc/spm_load from capture_spm_load: no capture_spm_load at PCO_SPM_LOAD_CAPTURE='${PCO_SPM_LOAD_CAPTURE-}'" \
    "or beside PCO_SHC='${PCO_SHC-}' (tools/cts/deps-env.sh --build PCO_SPM_LOAD_CAPTURE, or ninja -C <mesa>/build" \
    "src/imagination/vulkan/capture_spm_load in a tree built by tools/pco_shc/build_pco_shc.sh): the load shader was" \
    "NOT shown to be what Mesa's pco makes"
  exit 77
fi
if [ "${1-}" = --capture ]; then
  echo "$cap"
  exit 0
fi
python3 tools/pco_shc/gen_spm_load.py capture "$cap" --check
