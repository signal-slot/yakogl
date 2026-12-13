#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The partial render's load shader (tools/pco_shc/spm_load/) regenerated
# with the same Mesa build's capture_spm_load (tools/pco_shc/README.md) and
# compared byte for byte. The program is tools/cts/deps.toml's
# PCO_SPM_LOAD_CAPTURE (deps-env.sh prints it; `deps-env.sh --check` says
# missing on a host prepared before the entry, and `--build
# PCO_SPM_LOAD_CAPTURE` makes it beside pco_shc); without the variable it
# is looked for beside PCO_SHC: the tools/README.md form (PCO_SHC in the
# build directory, or a link into it), then the deps layout's tree at
# <PCO_SHC's directory>.src. Without PCO_SHC the row is a gap; with a
# PCO_SHC and no program the row is a gap naming the build, never a pass
# (--probe). Not in --quick. Its input key is key_spm_load (tools/check.sh),
# which asks --capture for the program.
#
#   pvr-spm-load.sh             the row
#   pvr-spm-load.sh --probe     exit 0, or exit 1 and the gap's text
#   pvr-spm-load.sh --capture   the capture_spm_load the row runs
# gate-row: row: gen     tools/pco_shc/spm_load == gen_spm_load.py capture (capture_spm_load of PCO_SHC's build)
# gate-row: run: tools/gate/rows/pvr-spm-load.sh
# gate-row: gap-unless: tools/gate/rows/pvr-spm-load.sh --probe
# gate-row: scope: pvr
# gate-row: rowkey: key_spm_load
# gate-row: quick: no
# gate-row: reads: tools/pco_shc/**
set -u
capture() {
  local p
  [ -n "${PCO_SHC-}" ] && [ -x "${PCO_SHC-}" ] || return 1
  for p in "${PCO_SPM_LOAD_CAPTURE-}" \
    "$(dirname "$(readlink -f "$PCO_SHC")")/capture_spm_load" \
    "$(dirname "$PCO_SHC").src/mesa-26.2.1/build/src/imagination/vulkan/capture_spm_load"; do
    if [ -n "$p" ] && [ -x "$p" ]; then echo "$p"; return 0; fi
  done
  return 1
}
case "${1-}" in
--probe)
  if [ -z "${PCO_SHC-}" ] || [ ! -x "${PCO_SHC-}" ]; then
    echo "tools/pco_shc/spm_load from capture_spm_load: no pco_shc at PCO_SHC='${PCO_SHC-}' (set PCO_SHC): the load shader was NOT shown to be what Mesa's pco makes"
    exit 1
  fi
  capture > /dev/null && exit 0
  echo "tools/pco_shc/spm_load from capture_spm_load: no capture_spm_load at PCO_SPM_LOAD_CAPTURE='${PCO_SPM_LOAD_CAPTURE-}' or beside PCO_SHC='$PCO_SHC' (tools/cts/deps-env.sh --build PCO_SPM_LOAD_CAPTURE, or ninja -C <mesa>/build src/imagination/vulkan/capture_spm_load in a tree built by tools/pco_shc/build_pco_shc.sh): the load shader was NOT shown to be what Mesa's pco makes"
  exit 1
  ;;
--capture)
  capture
  exit
  ;;
esac
cap=$(capture) || { echo "pvr-spm-load.sh: no capture_spm_load (--probe says why)"; exit 1; }
python3 tools/pco_shc/gen_spm_load.py capture "$cap" --check
