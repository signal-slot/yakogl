#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# pi5-refusals.py on synthetic Pi 5 dEQP consoles, and --check of
# pi5-family-refusals.txt against pi5-full-tree.txt, the mustpass list and
# the refusal texts of src/v3d/*.rs. Host only.
# gate-row: row: tools   pi5-refusals-selftest.sh (the Pi 5 dEQP expected refusals: records named, the families file checked)
# gate-row: run: no_board_env bash tools/cts/pi5-refusals-selftest.sh
# gate-row: reads: src/** tools/cts/gles2-mustpass.txt tools/cts/pi5-family-refusals.txt
# gate-row:   tools/cts/pi5-full-tree.txt tools/cts/pi5-refusals.py
# gate-row:   tools/cts/testdata/pi5-refusals/**
#
# The self-test of tools/cts/pi5-refusals.py, without a board: synthetic
# consoles and a refusals file are read against a synthetic families file
# (expected, new and missing refusals, a kind logged once, a timing verdict),
# and --check is run on the real tools/cts/pi5-family-refusals.txt against
# pi5-full-tree.txt, gles2-mustpass.txt and src/v3d/*.rs, and on a families
# file with a bad text, image and count (each named). Then the real file on
# consoles of images D, T1, XT and FB2 built from mustpass names (D, T1 and
# FB2 with the retired no-texture line added: the product table samples
# textures now, so no source has its text): one text is
# one family (the texture refusal of D and T1), the multisampled
# render-to-texture NotSupported is a family of its own, FB2's textured
# fbo.render cases are in scope and its renderbuffer colour clears are not;
# and --check names a family whose text an earlier family's text takes first.
#
#   bash tools/cts/pi5-refusals-selftest.sh
#
# Host only, about a second.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
TOOL=$HERE/pi5-refusals.py
fails=0
ok() { echo "  ok    $1"; }
bad() { fails=$((fails + 1)); echo "  FAIL  $1"; }
check() { if "${@:2}"; then ok "$1"; else bad "$1"; fi; }

tmp=$(mktemp -d "${TMPDIR:-/tmp}/pi5-refusals.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
P=dEQP-GLES2.functional

printf 'f1\tCauseOne\tdeqp\tno such thing\tSMALL=2:%s.a.one,%s.a.two\nf2\tCauseTwo\tdeqp\tdraw broke\tSMALL:%s.b.*;FF=1:%s.c.x\n' "$P" "$P" "$P" "$P" > "$tmp/fam.txt"
{
  echo "Test case '$P.a.one'.."
  echo "deqp: NotSupported $P.a.one"
  echo "  NotSupported (no such thing)"
  echo "Test case '$P.a.two'.."
  echo "deqp: NotSupported $P.a.two"
  echo "  NotSupported (no such thing)"
  echo "Test case '$P.b.q'.."
  echo "yakogl/v3d71: draw refused: draw broke here"
  echo "deqp: Fail $P.b.q"
  echo "Test case '$P.b.r'.."
  echo "deqp: Fail $P.b.r"
  echo "Test case '$P.z.new'.."
  echo "yakogl/v3d71: draw refused: something unheard of"
  echo "deqp: Fail $P.z.new"
  echo "Test case '$P.z.bare'.."
  echo "deqp: Crash $P.z.bare"
  echo "Test case '$P.a.three'.."
  echo "deqp: NotSupported $P.a.three"
  echo "  NotSupported (no such thing)"
  echo "Test case '$P.w.slow'.."
  echo "deqp: CompatibilityWarning $P.w.slow"
  echo "Test case '$P.p.ok'.."
  echo "deqp: Pass $P.p.ok"
} > "$tmp/s.txt"

python3 -I "$TOOL" --families "$tmp/fam.txt" SMALL="$tmp/s.txt" > "$tmp/out.txt" 2>&1
check "a record with new causes exits 1" test $? -eq 1
check "f1 is expected for its two cases" grep -q "^  expected  CauseOne \[f1\]: 2 case(s): .*a.one, .*a.two$" "$tmp/out.txt"
check "f2 is expected for the case with a line and the one logged once" grep -q "^  expected  CauseTwo \[f2\]: 2 case(s): .*b.q, .*b.r$" "$tmp/out.txt"
check "an unknown refusal is NEW with its text" grep -q "^  NEW       something unheard of \[Fail\]: 1 case(s): .*z.new$" "$tmp/out.txt"
check "a non-pass with no line is NEW" grep -q "^  NEW       no refusal line (Crash) \[Crash\]: 1 case(s): .*z.bare$" "$tmp/out.txt"
check "a family's text outside its scope is NEW" grep -q "^  NEW       CauseOne (no such thing) on a case outside its scope in image SMALL: 1 case(s): .*a.three$" "$tmp/out.txt"
check "a timing verdict is counted, not named" grep -q "1 timing-verdict case(s)" "$tmp/out.txt"
check "Pass is not a case to name" test "$(grep -c 'p.ok' "$tmp/out.txt")" -eq 0

# the same cases through the image FF: f2's FF scope is =1 and the record has none
printf 'deqp: Pass %s.c.x\n' "$P" > "$tmp/f.txt"
python3 -I "$TOOL" --families "$tmp/fam.txt" FF="$tmp/f.txt" > "$tmp/outf.txt" 2>&1
check "an expected family of the image that did not appear is MISSING (exit 1)" \
  bash -c 'grep -q "^  MISSING   CauseTwo \[f2\]: expected 1 case(s), saw 0$" "$1" && grep -q "0 non-pass" "$1"' _ "$tmp/outf.txt"

# a clean record: exactly the expected cases
{
  echo "Test case '$P.a.one'.."; echo "deqp: NotSupported $P.a.one"; echo "  NotSupported (no such thing)"
  echo "Test case '$P.a.two'.."; echo "deqp: NotSupported $P.a.two"; echo "  NotSupported (no such thing)"
  echo "Test case '$P.b.q'.."; echo "yakogl/v3d71: draw refused: draw broke"; echo "deqp: Fail $P.b.q"
} > "$tmp/c.txt"
python3 -I "$TOOL" --families "$tmp/fam.txt" SMALL="$tmp/c.txt" > "$tmp/outc.txt" 2>&1
check "the expected cases only: exit 0, 0 new or missing" bash -c '[ $1 -eq 0 ] && grep -q "^pi5-refusals: 0 new or missing$" "$2"' _ $? "$tmp/outc.txt"
# more cases than =N
printf 'f1\tCauseOne\tdeqp\tno such thing\tSMALL=1:%s.a.*\n' "$P" > "$tmp/fam1.txt"
python3 -I "$TOOL" --families "$tmp/fam1.txt" SMALL="$tmp/c.txt" > "$tmp/outn.txt" 2>&1
check "more cases than the scope's =N are NEW" grep -q "^  NEW       CauseOne: 2 case(s), the scope expects 1: " "$tmp/outn.txt"

# board.sh's console.txt: the same console with an 'HH:MM:SS ' prefix on every
# line (testdata/pi5-refusals/prefixed.txt) classifies like the unprefixed one
TD=$HERE/testdata/pi5-refusals
python3 -I "$TOOL" --families "$tmp/fam.txt" SMALL="$TD/prefixed.txt" > "$tmp/outp.txt" 2>&1
mkdir "$tmp/plain"
sed -E 's/^[0-9]{2}:[0-9]{2}:[0-9]{2} //' "$TD/prefixed.txt" > "$tmp/plain/prefixed.txt"
python3 -I "$TOOL" --families "$tmp/fam.txt" SMALL="$tmp/plain/prefixed.txt" > "$tmp/outq.txt" 2>&1
check "a time-prefixed console classifies like the unprefixed one" bash -c 'cmp -s "$1" "$2" && grep -q "expected  CauseOne \[f1\]: 2 case" "$1" && grep -q "NEW       something unheard of" "$1"' _ "$tmp/outp.txt" "$tmp/outq.txt"

# a refusals file (case TAB refusal), the label from record_SW<n>_<LABEL>.txt
printf '%s.a.one\tno such thing\n%s.a.two\tno such thing\n%s.b.q\tdraw broke\n' "$P" "$P" "$P" > "$tmp/record_SW3_SMALL.txt"
python3 -I "$TOOL" --families "$tmp/fam.txt" "$tmp/record_SW3_SMALL.txt" > "$tmp/outt.txt" 2>&1
check "a refusals file is read, the label from the file name" bash -c '[ $1 -eq 0 ] && grep -q "== image SMALL " "$2"' _ $? "$tmp/outt.txt"

# usage and read errors
python3 -I "$TOOL" --families "$tmp/fam.txt" "$tmp/c.txt" > /dev/null 2>"$tmp/e1.txt"
check "no LABEL and no record_SW name exits 2" bash -c '[ $1 -eq 2 ] && grep -q "no LABEL=" "$2"' _ $? "$tmp/e1.txt"
python3 -I "$TOOL" --families "$tmp/fam.txt" SMALL="$tmp/none.txt" > /dev/null 2>&1
check "an unreadable record exits 2" test $? -eq 2
python3 -I "$TOOL" > /dev/null 2>&1
check "no argument exits 2" test $? -eq 2
printf 'f\tC\tbogus\tt\tSMALL:*\n' > "$tmp/badsrc.txt"
python3 -I "$TOOL" --families "$tmp/badsrc.txt" SMALL="$tmp/c.txt" > /dev/null 2>"$tmp/e2.txt"
check "a families line with an unknown source exits 2" bash -c '[ $1 -eq 2 ] && grep -q "is not v3d71 or deqp" "$2"' _ $? "$tmp/e2.txt"

# --check: the real file, then a synthetic one with three faults
python3 -I "$TOOL" --check > "$tmp/chk.txt" 2>&1
check "--check: the real families file agrees with the tree, the mustpass list and src/v3d" test $? -eq 0
printf 'x\tC\tv3d71\ta text that no source file has\tSMALL:%s.depth_range.*\ny\tC\tdeqp\tt\tNOPE:*\nz\tC\tdeqp\tt\tSMALL=99:%s.depth_range.*\n' "$P" "$P" > "$tmp/badfam.txt"
python3 -I "$TOOL" --check --families "$tmp/badfam.txt" > "$tmp/chk2.txt" 2>&1
check "--check names a text no source has" grep -q "^pi5-refusals: x: the text 'a text that no source file has' occurs in no " "$tmp/chk2.txt"
check "--check names an image the tree lacks" grep -q "^pi5-refusals: y: image NOPE is not in the tree table$" "$tmp/chk2.txt"
check "--check names a count beyond the matching cases" grep -q "^pi5-refusals: z: =99 but only [0-9]* case(s) of image SMALL match$" "$tmp/chk2.txt"

# the real file's measured cases: the six depth_range cases and the 16 multisample cases
{
  for c in compare write; do for k in half_to_half one_to_one zero_to_zero; do
    echo "Test case '$P.depth_range.$c.$k'.."; echo "yakogl/v3d71: draw refused: V3D 7.1: a depth range whose Z scale is under 0.01 (it needs the no-guardband clipper packet)"; echo "deqp: Fail $P.depth_range.$c.$k"
  done; done
} > "$tmp/small.txt"
python3 -I "$TOOL" SMALL="$tmp/small.txt" > "$tmp/outs.txt" 2>&1
check "the measured SMALL record (6 DepthScaleTooSmall) is entirely expected" bash -c '[ $1 -eq 0 ] && grep -q "expected  DepthScaleTooSmall \[depth-scale\]: 6 case(s)" "$2"' _ $? "$tmp/outs.txt"

# The real file on the images of item 12, with case names from the mustpass
# list. A product build logs a refusal kind once: the first case of a kind
# has the "draw refused" line, the later ones only their status. The texture
# refusal of D, T1 and FB2 is the retired no-texture family (REF_NO_TEXTURES,
# gone since the product table samples textures), added to a copy of the real
# file with the scopes these consoles use.
MP=$HERE/gles2-mustpass.txt
NT="yakogl/v3d71: draw refused: V3D 7.1: the table samples no texture in this build (the texture path is host-test only)"
FBT="$P.fbo.render.color.*,$P.fbo.render.color_clear.tex2d_*,$P.fbo.render.depth.*,$P.fbo.render.recreate_*"
FBT="$FBT,$P.fbo.render.repeated_clear.*,$P.fbo.render.resize.*,$P.fbo.render.shared_colorbuffer.*"
FBT="$FBT,$P.fbo.render.shared_colorbuffer_clear.tex2d_*,$P.fbo.render.shared_depthbuffer.*,$P.fbo.render.stencil.*"
FBT="$FBT,$P.fbo.render.stencil_clear.*,$P.fbo.render.texsubimage.*"
{
  cat "$HERE/pi5-family-refusals.txt"
  printf 'no-texture\tREF_NO_TEXTURES\tv3d71\tthe table samples no texture in this build\tD=5:%s.shaders.discard.*_texture;E:%s.shaders.struct.uniform.sampler_*;FB2:%s;T1:*\n' "$P" "$P" "$FBT"
} > "$tmp/fam-nt.txt"
console() { # console <refusal line or -> <status> <case>...: one case per name
  local line=$1 status=$2 first=1; shift 2
  for c in "$@"; do
    echo "Test case '$c'.."
    if [ "$first" = 1 ] && [ "$line" != - ]; then echo "$line"; fi
    first=0
    echo "deqp: $status $c"
  done
}

# (a) one text, one family: the texture refusal of image D (discard) and of
# image T1 are the same REF_NO_TEXTURES family, expected in both
mapfile -t dtex < <(grep -E "^$P\.shaders\.discard\..*_texture$" "$MP")
mapfile -t dfc < <(grep -E "^$P\.shaders\.builtin_variable\.(fragcoord_xyz|pointcoord)$" "$MP")
{
  console "$NT" Fail "${dtex[@]}"
  console "yakogl/v3d71: draw refused: uniform71: gl_FragCoord/gl_PointCoord y transform (contents 0x5) is not given on 7.1 yet" Fail "${dfc[@]}"
} > "$tmp/d.txt"
python3 -I "$TOOL" --families "$tmp/fam-nt.txt" D="$tmp/d.txt" > "$tmp/outd.txt" 2>&1
check "image D: the discard texture cases and gl_FragCoord y are expected, nothing new" \
  bash -c '[ $1 -eq 0 ] && grep -q "expected  REF_NO_TEXTURES \[no-texture\]" "$2" && grep -q "expected  uniform71::Refusal::FragCoordY" "$2"' _ $? "$tmp/outd.txt"
mapfile -t t1 < <(grep -E "^$P\.texture\.(completeness|format|wrap)\." "$MP" | head -n 3)
console "$NT" Fail "${t1[@]}" > "$tmp/t1.txt"
python3 -I "$TOOL" --families "$tmp/fam-nt.txt" T1="$tmp/t1.txt" > "$tmp/outt1.txt" 2>&1
check "image T1: the same texture text is the same family, expected, not outside a scope" \
  bash -c '[ $1 -eq 0 ] && grep -q "expected  REF_NO_TEXTURES \[no-texture\]" "$2" && ! grep -q "outside its scope" "$2"' _ $? "$tmp/outt1.txt"
printf 'a\tC\tdeqp\tsame words\tSMALL:*\nb\tC\tdeqp\tthe same words here\tFF:*\n' > "$tmp/shadow.txt"
python3 -I "$TOOL" --check --families "$tmp/shadow.txt" > "$tmp/chk3.txt" 2>&1
check "--check names a family whose text an earlier family's text takes first" \
  bash -c '[ $1 -eq 1 ] && grep -q "^pi5-refusals: b: its text holds a.s text .same words., which takes every case first$" "$2"' _ $? "$tmp/chk3.txt"

# image E: the struct.uniform.sampler_* cases sample a texture too, the same
# family with E's scope
mapfile -t esm < <(grep -E "^$P\.shaders\.struct\.uniform\.sampler_" "$MP")
console "$NT" Fail "${esm[@]}" > "$tmp/e.txt"
python3 -I "$TOOL" --families "$tmp/fam-nt.txt" E="$tmp/e.txt" > "$tmp/oute.txt" 2>&1
check "image E: the sampler_* cases are the no-texture family, expected, not outside a scope" \
  bash -c '[ $1 -eq 0 ] && grep -q "expected  REF_NO_TEXTURES \[no-texture\]" "$2" && ! grep -q "outside its scope" "$2"' _ $? "$tmp/oute.txt"

# (b) image XT: multisampled_render_to_texture is dEQP's own NotSupported for
# the missing extension, a family of its own beside clip_control's
mapfile -t ms < <(grep -E "^$P\.multisampled_render_to_texture\." "$MP")
mapfile -t cc < <(grep -E "^$P\.clip_control\." "$MP")
mapfile -t dm < <(grep -E "^$P\.debug_marker\." "$MP")
{
  for c in "${cc[@]}"; do echo "Test case '$c'.."; echo "deqp: NotSupported $c"; echo "  NotSupported (Required extension EXT_clip_control is not supported)"; done
  for c in "${ms[@]}"; do echo "Test case '$c'.."; echo "deqp: NotSupported $c"; echo "  NotSupported (EXT_multisampled_render_to_texture is not supported)"; done
  for c in "${dm[@]}"; do echo "Test case '$c'.."; echo "deqp: Pass $c"; done
} > "$tmp/xt.txt"
python3 -I "$TOOL" XT="$tmp/xt.txt" > "$tmp/outxt.txt" 2>&1
check "image XT: the MSRTT NotSupported is its own family, expected, beside clip_control" \
  bash -c '[ $1 -eq 0 ] && grep -q "expected  NoMultisampledRenderToTexture \[msrtt\]" "$2" && grep -q "expected  NoClipControlExtension \[clip-control\]" "$2"' _ $? "$tmp/outxt.txt"
{ echo "Test case '${ms[0]}'.."; echo "deqp: NotSupported ${ms[0]}"; echo "  NotSupported (No multisample buffers)"; } > "$tmp/xt2.txt"
python3 -I "$TOOL" XT="$tmp/xt2.txt" > "$tmp/outxt2.txt" 2>&1
check "image XT: the multisample family's text on an MSRTT case is outside its scope" \
  grep -q "^  NEW       NoMultisampleBuffers (No multisample buffers) on a case outside its scope in image XT: " "$tmp/outxt2.txt"

# (c) image FB2: fbo.render's textured draws are REF_NO_TEXTURES; the
# renderbuffer colour clears sample nothing and are outside the scope
mapfile -t fbt < <(grep -E "^$P\.fbo\.render\." "$MP" | grep -Ev "\.(color_clear|shared_colorbuffer_clear)\.rbo_")
mapfile -t fbr < <(grep -E "^$P\.fbo\.render\.(color_clear|shared_colorbuffer_clear)\.rbo_" "$MP")
{ console "$NT" Fail "${fbt[@]}"; console - Pass "${fbr[@]}"; } > "$tmp/fb2.txt"
python3 -I "$TOOL" --families "$tmp/fam-nt.txt" FB2="$tmp/fb2.txt" > "$tmp/outfb2.txt" 2>&1
check "image FB2: every textured fbo.render case is expected REF_NO_TEXTURES, nothing new" \
  bash -c '[ $1 -eq 0 ] && grep -q "expected  REF_NO_TEXTURES \[no-texture\]" "$2"' _ $? "$tmp/outfb2.txt"
console "$NT" Fail "${fbr[0]}" > "$tmp/fb2r.txt"
python3 -I "$TOOL" --families "$tmp/fam-nt.txt" FB2="$tmp/fb2r.txt" > "$tmp/outfb2r.txt" 2>&1
check "image FB2: a texture refusal on a renderbuffer colour clear is outside the scope" \
  grep -q "^  NEW       REF_NO_TEXTURES (the table samples no texture in this build) on a case outside its scope in image FB2: " "$tmp/outfb2r.txt"

if [ "$fails" -eq 0 ]; then echo "pi5-refusals-selftest: all checks passed"; else echo "pi5-refusals-selftest: $fails FAILED" >&2; fi
[ "$fails" -eq 0 ]
