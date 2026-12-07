#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Sort each non-Pass line of an AM62P dEQP-GLES3 not-pass TSV into a cause.

usage: python3 -I tools/cts/am62p-notpass-causes.py [--strict] [--list] TSV

The TSV is a not-pass list, for example what `slices.py families --board am62p
--set gles3 --rules tools/cts/am62p-gles3-families --tsv` prints (lines '#...'
are header; the rest are '<outcome>\\t<case>\\t<first message line>', a 4th
column is not read). Every line is tried against
the RULES table below, in order; the first rule that matches takes the line.
The output is a per-cause count with the document that states the cause, then
the lines no rule took ('unattributed'). Exit 0 always; with --strict exit 1
if any line is unattributed. --list also prints each cause's cases.

A cause whose status is 'open' is one the document names but does not explain
(cause unknown, or no host verdict yet); the line is attributed to that
documented row, not explained.
"""
import os
import re
import sys

# ---------------------------------------------------------------------------
# THE TABLE. One row per rule, first match wins, so the specific rows come
# before the general ones. Fields:
#   id      cause id (K1..K6 are texture-failure-map.md section 2.2.1)
#   status  outcomes the rule takes: a set of Fail/NotSupported/QualityWarning/
#           NoResult, or None for any
#   name    regex (re.search) on the case name without the prefix
#           'dEQP-GLES3.functional.'
#   msg     regex (re.search) on the message column, or None
#   state   'known' (the document gives the cause) or 'open'
#   ref     document and section (docs/es3/ unless a path is given)
#   text    one line of what the cause is
# ---------------------------------------------------------------------------
F, NS, QW, NR = "Fail", "NotSupported", "QualityWarning", "NoResult"
SPEC = r"^texture\.specification\."
INT = r"(?:(?:r|rg|rgb|rgba)(?:8|16|32)u?i|rgb10_a2ui)"

RULES = [
    # --- NoResult: the run never reported (the 3D linear_mipmap_linear images)
    ("NR-3D-LML", {NR}, r"^texture\.filtering\.3d\..*_linear_mipmap_linear$", None, "known",
     "docs/notes/pvr-3d-mipmap-hang.md section 8; texture-failure-map.md section 2.1 (filtering.3d)",
     "3D linear_mipmap_linear: no result (issue #1285, level-0 slice grid, slow check)"),
    ("NR-OTHER", {NR}, r"", None, "open", "docs/notes/pvr-3d-mipmap-hang.md", "no result, outside the 3D mip images"),

    # --- texture.specification: K1..K6 (texture-failure-map.md 2.2.1)
    ("K6", {F}, SPEC + r"texstorage3d\.size\.2d_array_64x32x3_7_levels$", None, "known",
     "texture-failure-map.md 2.2.1 K6", "stacked 2D array: smallest levels under one row per layer"),
    ("K1b", {F}, SPEC + r"random_teximage2d\.cube_", None, "known",
     "texture-failure-map.md 2.2.1 K1b", "integer cube sampler refused by the compiler (POT sides)"),
    ("K1", {F}, SPEC + r"(?:basic_teximage2d|basic_texsubimage2d|teximage2d_pbo|texsubimage2d_pbo)\." + INT + r"_cube$",
     None, "known", "texture-failure-map.md 2.2.1 K1", "integer cube sampler refused by the compiler"),
    ("K1", {F}, SPEC + r"(?:teximage3d_pbo|texsubimage3d_pbo)\." + INT + r"_(?:2d_array|3d)$",
     None, "known", "texture-failure-map.md 2.2.1 K1", "integer 3D / 2D-array sampler refused by the compiler"),
    ("K2", {F}, SPEC + r"(?:(?:basic_teximage2d|basic_texsubimage2d|teximage2d_pbo|texsubimage2d_pbo)\.rgba32f_(?:2d|cube)"
     r"|(?:teximage3d_pbo|texsubimage3d_pbo)\.rgba32f_(?:3d|2d_array)"
     r"|texstorage2d\.format\.rgba32f_2d"
     r"|(?:teximage3d|texsubimage2d|texsubimage3d)_unpack_params\.rgba32f_complex)$",
     None, "known", "texture-failure-map.md 2.2.1 K2 (fixed by ecd9743e)", "RGBA32F stored as halves: values above 65504 became infinity"),
    ("K3", {F}, SPEC + r"texstorage2d\.(?:format\..*_cube|size\.cube_57x57_[26]_levels)$", None, "known",
     "texture-failure-map.md 2.2.1 K3", "NPOT cube keeps only its base level (src/gl change)"),
    ("K4", {F}, SPEC + r"(?:basic_teximage3d\..*_2d_array|texstorage3d\.format\..*_2d_array"
     r"|texstorage3d\.size\.2d_array_57x63x5_2_levels|texsubimage3d_depth\..*)$", None, "known",
     "texture-failure-map.md 2.2.1 K4", "NPOT 2D array keeps only its base level (src/gl change)"),
    ("K5", {F}, SPEC + r"(?:basic_teximage3d\..*_3d|basic_texsubimage3d\..*_3d|texstorage3d\.format\..*_3d"
     r"|texstorage3d\.size\.3d_.*)$", None, "known",
     "texture-failure-map.md 2.2.1 K5", "mipmapped 3D samples level 0 of its slice grid (native 3D)"),

    # --- fbo (fbo-fix-designs.md section 0, sections 1-8)
    ("FBO-5", {F}, r"^fbo\.color\.tex3d\.(?:r|rg)(?:8|16|32)u?i$", None, "known",
     "fbo-fix-designs.md 5", "3D slice of an R/RG integer format"),
    ("FBO-1", {F}, r"^fbo\.(?:color\.(?:tex2d|tex2darray|texcube|tex3d)\.|invalidate\.format\.|"
     r"render\.(?:recreate_color|resize)\.tex2d_)(?:r|rg)(?:8|16|32)u?i(?:_|$)", None, "known",
     "fbo-fix-designs.md 1", "R/RG integer colour textures and renderbuffers stored as RGBA (fbo-rint)"),
    ("FBO-2", {F}, r"^fbo\.msaa\.[24]_samples\.", None, "known",
     "fbo-fix-designs.md 2", "4x MSAA depth/stencil resolve blit refused (fbo-msaablit)"),
    ("FBO-3", {F}, r"^fbo\.color\.texcube\.", None, "known",
     "fbo-fix-designs.md 3", "cube faces rendered through an FBO, sampled by a native-cube program"),
    ("FBO-4", {F}, r"^fbo\.color\.tex3d\.", None, "known",
     "fbo-fix-designs.md 4", "3D slices rendered through an FBO, sampled through the slice grid"),
    ("FBO-6", {F}, r"^fbo\.(?:blit\.default_framebuffer\.r8_|color\.blend\.(?:r8|rg8)_|"
     r"render\.shared_colorbuffer(?:_clear)?\.)", None, "known",
     "fbo-fix-designs.md 6", "R8 / RG8 / RG16F targets keep lanes the format lacks"),
    ("FBO-7", {F}, r"^fbo\.invalidate\.(?:sub|whole)\.unbind_blit_msaa_", None, "known",
     "fbo-fix-designs.md 7", "4x blit that carries a depth plane (joins fbo-msaablit)"),
    ("FBO-8", {F}, r"^fbo\.depth\.depth_(?:test|write)_clamp\.", None, "known",
     "fbo-fix-designs.md 8", "per-fragment gl_FragDepth (joins the shaders.fragdepth cause)"),

    # --- fragment_out (int-rt-gc.md section 6)
    ("FO-B", {F}, r"^fragment_out\.array\.(?:int|uint)\.", None, "known",
     "int-rt-gc.md 6.1, 6.2", "integer MRT clusters B1 (48) and B2 (24)"),
    ("FO-RANDOM", {F}, r"^fragment_out\.random\.", None, "known",
     "int-rt-gc.md 6.3-6.6", "random draw-buffer mixes: clusters C, D1-D3, E1, E3"),
    ("FO-ARRAY-FLOAT", {F}, r"^fragment_out\.array\.float\.", None, "known",
     "docs/notes/pvr-fragout-array-float.md", "three RG16F/RGBA16F outputs: the third is spilled to tile buffer 0 and draws wrong"),

    # --- state_query, uniform_api, qualification_order (backend-caps.md 11)
    ("S-A", {F}, r"^(?:implementation_limits\.max_(?:color_attachments|draw_buffers)|"
     r"state_query\.integers\.max_(?:color_attachments|draw_buffers)_)", None, "known",
     "backend-caps.md 11.4", "the PowerVR answers 3 draw buffers / colour attachments"),
    ("S-B", {F}, r"max_vertex_output_components", None, "known",
     "backend-caps.md 11.5", "GL_MAX_VERTEX_OUTPUT_COMPONENTS is 60 on the PowerVR"),
    ("S-C", {F}, r"^state_query\.rbo\.renderbuffer_component_size_color", None, "known",
     "backend-caps.md 11.6", "GL_RGB10_A2 renderbuffer held as RGBA8"),
    ("S-D", {F}, r"^uniform_api\.random\.83$", None, "known",
     "backend-caps.md 11.7", "vertex shader did not fit the shader image (fixed a0ee07e3)"),
    ("S-E", {F}, r"^shaders\.qualification_order\.variables\.valid", None, "known",
     "docs/notes/pvr-centroid-scalar.md", "vertex shader adjacent constant outputs: a repeated output write over the constant registers (fixed by pvr-vs-const-uvsw)"),
    ("S-F", {NS}, r"^(?:state_query\.indexed\.|negative_api\.fragment\..*i$|draw_buffers_indexed\.)", None, "known",
     "backend-caps.md 11.9", "GL_EXT_draw_buffers_indexed (and advanced blend) not claimed; not ES 3.0"),

    # --- shaders (shader-failure-map.md section 2, int-rt-gc.md)
    ("SH-MODF", {F}, r"^shaders\.builtin_functions\.common\.modf", None, "known",
     "shader-failure-map.md 2 (builtin_functions); int-rt-gc.md 6.1; docs/notes/pvr-int-mixed-targets.md 2.2",
     "modf writes two RGBA32UI outputs, eight dwords past the four output registers; the one-layout "
     "tile-buffer spill landed at e4f6c2025 (inv-modf) with its host check at 82d57b468, not yet re-run on the board"),
    ("SH-PREC-MAT", {F, QW}, r"^shaders\.builtin_functions\.precision\.(?:matrixcompmult|outerproduct|transpose)", None, "known",
     "docs/notes/pvr-precision-matrix.md",
     "not a precision defect: dEQP writes each matrix column to its own 32-bit integer attachment, past the four "
     "output registers; fixed at c72c90f8 (four draw buffers) and e4f6c2025 (tile-buffer spill), not yet re-run on the board"),
    ("SH-PREC", {F, QW}, r"^shaders\.builtin_functions\.precision\.", None, "known",
     "docs/notes/pvr-precision-scalar.md", "precision cases outside the bound (sign, tanh, ...)"),
    ("SH-DERIV", {F}, r"^shaders\.derivate\.", None, "known",
     "shader-failure-map.md 2 (derivate)", "RGBA32UI / 4-sample surface of the derivative texture cases"),
    ("SH-FRAGDEPTH", {F}, r"^shaders\.fragdepth\.", None, "known",
     "docs/notes/gl-fragdepth.md 4; shader-failure-map.md 2 (fragdepth); fbo-fix-designs.md 8",
     "gl_FragDepth written after control flow: the depthf ISP feedback group lacked the output-lock check "
     "(the TSV's pvr-fragdepth-olchk), fixed at d2e866618, not yet re-run on the board"),
    ("SH-TEXFN", {F}, r"^shaders\.texture_functions\.", None, "known",
     "shader-failure-map.md 2 (texture_functions); texture-failure-map.md", "2D-array / 3D / textureSize look-ups"),

    # --- texture.* outside specification (texture-failure-map.md 2.1)
    ("T-SHADOW", {F, QW}, r"^texture\.shadow\.", None, "known",
     "texture-failure-map.md 2.1 (shadow)", "shadow look-ups: compare, stacked 2D array, low-quality result"),
    ("T-FILTER", {F}, r"^texture\.filtering\.(?:2d|cube|2d_array|3d)\.", None, "known",
     "texture-failure-map.md 2.1 (filtering); docs/notes/pvr-3d-mipmap-hang.md", "2D array stacking; 3D slice grid; NPOT levels"),
    ("T-ETC2-SRGBA", {F}, r"^texture\.(?:wrap|format\.compressed)\.etc2_eac_srgb8_alpha8", None, "known",
     "docs/notes/pvr-etc2-eac.md 6; docs/notes/pvr-tex-format-sized.md 3.3 (F6) and 6",
     "ETC2 RGBA sRGB: the image word clears alpha_msb where Mesa sets it, so the TPU gamma leaves channel 0 linear"),
    ("T-FORMAT", {F}, r"^texture\.format\.", None, "known",
     "texture-failure-map.md 2.1 (format.sized)", "integer / sized formats sampled or uploaded wrongly"),
    ("T-UNITS", {F}, r"^texture\.units\.", None, "known",
     "docs/notes/pvr-tex-units.md", "mixed-type texture units: each row fails by a defect another family records"),
    ("T-VERTEX", {F}, r"^texture\.vertex\.", None, "known",
     "docs/notes/pvr-vertex-texture-es3.md", "2D array and 3D fetches from the vertex shader take the stacked / slice-grid path"),
    ("T-MIPMAP", {F}, r"^texture\.mipmap\.", None, "known",
     "texture-failure-map.md 2.1 (mipmap.3d)", "3D mip selection, bias on 3D, NPOT levels"),
    ("T-SWIZZLE", {F}, r"^texture\.swizzle\.", None, "known",
     "docs/notes/pvr-tex-swizzle-es3.md (fixed by 2df189df)", "swizzle not in the texture state at ad2b5ed; 83/83 pass at b25997e4"),

    # --- vertex_arrays
    ("VA", {F}, r"^vertex_arrays\.single_attribute\.", None, "known",
     "docs/notes/pvr-vertex-arrays-es3.md", "packed and half-float vertex attribute conversion in the GL core"),

    # --- rasterization quality warnings
    ("QW-RAST", {QW}, r"^rasterization\.", None, "known",
     "docs/notes/pvr-rasterization-qw.md",
     "PowerVR line rules, accepted: 1 px lines take major-axis weights (dEQP QualityWarning); "
     "4x wide lines stay the non-antialiased parallelogram (dEQP CompatibilityWarning)"),

    # --- NotSupported (texture-failure-map.md 3, backend-caps.md 3-4, srgb.md)
    ("NS-ASTC", {NS}, r"^texture\.(?:compressed\.astc|wrap\.astc_)", None, "known",
     "texture-failure-map.md 3", "ASTC: not an ES 3.0 requirement"),
    ("NS-ETC", {NS}, r"^texture\.(?:wrap\.(?:etc2|eac)|format\.compressed)", None, "known",
     "texture-failure-map.md 3; pvr-formats.md 2.4", "ETC2/EAC compressed formats"),
    ("NS-SRGB-R8RG8", {NS}, None, r"GL_EXT_texture_sRGB_(?:R8|RG8)", "known",
     "srgb.md (EXT_texture_sRGB_R8/RG8 not claimed)", "extension not claimed"),
    ("NS-FLOAT-RT", {NS}, None, r"requires GL_EXT_color_buffer_float|^Format not supported$|Unsupported attachment format", "known",
     "backend-caps.md 4 (EXT_color_buffer_float); int-rt-gc.md 3", "float colour targets need EXT_color_buffer_float"),
    ("NS-MSAA8", {NS}, r"^(?:fbo\.msaa\.8_samples|multisample\.fbo_8_samples)", None, "known",
     "backend-caps.md 3 (MAX_SAMPLES 4)", "8 samples exceed MAX_SAMPLES 4"),
    ("NS-MSAA-RGBA16F", {NS}, r"^fbo\.msaa\.[24]_samples\.rgba16f$", None, "known",
     "docs/notes/es3-msaa-renderbuffers.md (d), row fbo.msaa.{2,4}_samples colour", "float multisample colour renderbuffer: stays NotSupported"),
    ("NS-MSAA-DEFAULT-FB", {NS}, r"^multisample\.default_framebuffer\.", None, "known",
     "docs/notes/es3-msaa-renderbuffers.md (d), row multisample.default_framebuffer", "no 4x EGL config on the dEQP image (\"No multisample buffers\")"),
    ("NS-DEPTH-STENCIL", {NS}, None, r"Separate depth and stencil", "known",
     "docs/notes/pvr-separate-depth-stencil.md",
     "ES 3.0.6 4.4.4.2 requires FRAMEBUFFER_UNSUPPORTED for separate depth and stencil images; "
     "GL_EXT_separate_depth_stencil is optional, not claimed"),
    ("NS-MULTIVIEW", {NS}, r"^fbo\.multiview\.", None, "known",
     "fbo-fix-designs.md 10", "GL_OVR_multiview is an optional extension, not claimed; not ES 3.0"),
    ("NS-PBO-FLOAT", {NS}, r"^pbo\.renderbuffer\.", None, "known",
     "backend-caps.md 4 (EXT_color_buffer_float)", "float renderbuffer targets"),
]

# Optional 'fixed by <commit>' per cause: the commit on origin/main that fixes it,
# or '' when it is not on origin/main yet. When a build named in the TSV header is
# not an ancestor of the commit, the cause prints 'fixed after <build>'.
FIXED_BY = {
    "S-E": "9273b2dc1",           # pvr-vs-const-uvsw
    "T-ETC2-SRGBA": "",           # pvr-etc2-srgb-alpha: not on origin/main yet
    "S-C": "97289c5a3",           # pvr-rgb10a2-rt (RGB10_A2 renderbuffer sizes)
}


def tsv_builds(path):
    out = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            if not raw.startswith("#"):
                continue
            m = re.match(r"# rows [^:]*: build ([0-9a-f]{7,40})\b", raw)
            if m and m.group(1) not in out:
                out.append(m.group(1))
    return out


def fixed_after(build, commit):
    """True: the fix commit is newer than build (build is a proper ancestor of it); False: it is not; None: unknown."""
    import subprocess
    here = os.path.dirname(os.path.abspath(__file__))
    try:
        r = subprocess.run(["git", "-C", here, "merge-base", "--is-ancestor", build, commit],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        return None
    if r.returncode == 0:
        same = subprocess.run(["git", "-C", here, "rev-parse", build + "^{commit}", commit + "^{commit}"],
                              capture_output=True, text=True).stdout.split()
        return not (len(same) == 2 and same[0] == same[1])
    if r.returncode == 1:
        return False
    return None


def compile_rules():
    out = []
    for r in RULES:
        cid, st, name, msg, state, ref, text = r
        out.append((cid, st, re.compile(name) if name is not None else None,
                    re.compile(msg) if msg else None, state, ref, text))
    return out


def read_tsv(path):
    lines = []
    with open(path, encoding="utf-8") as f:
        for raw in f:
            raw = raw.rstrip("\n")
            if not raw or raw.startswith("#"):
                continue
            parts = raw.split("\t")
            if len(parts) < 2:
                continue
            lines.append((parts[0], parts[1], parts[2] if len(parts) > 2 else ""))
    return lines


def attribute(lines):
    rules = compile_rules()
    prefix = "dEQP-GLES3.functional."
    by_cause = {}
    unattr = []
    for outcome, case, msg in lines:
        short = case[len(prefix):] if case.startswith(prefix) else case
        for cid, st, nre, mre, state, ref, text in rules:
            if st is not None and outcome not in st:
                continue
            if nre is not None and not nre.search(short):
                continue
            if mre is not None and not mre.search(msg):
                continue
            by_cause.setdefault(cid, []).append((outcome, case))
            break
        else:
            unattr.append((outcome, case, msg))
    return by_cause, unattr


def main(argv):
    strict = "--strict" in argv
    listing = "--list" in argv
    args = [a for a in argv if not a.startswith("--")]
    if len(args) != 1:
        sys.stderr.write(__doc__)
        return 2
    lines = read_tsv(args[0])
    builds = tsv_builds(args[0])
    by_cause, unattr = attribute(lines)
    meta = {}
    for cid, st, nre, mre, state, ref, text in compile_rules():
        meta.setdefault(cid, (state, ref, text))
    print("cause\tcases\tstate\tdocument\twhat")
    order = [c for c in meta if c in by_cause]
    for cid in order:
        state, ref, text = meta[cid]
        print("%s\t%d\t%s\t%s\t%s" % (cid, len(by_cause[cid]), state, ref, text))
        commit = FIXED_BY.get(cid)
        if commit:
            for b in builds:
                fa = fixed_after(b, commit)
                if fa is True:
                    print("\tfixed by %s: fixed after %s" % (commit, b))
                elif fa is None:
                    print("\tfixed by %s: build %s not compared (no git, or unknown commit)" % (commit, b))
        if listing:
            for o, c in by_cause[cid]:
                print("\t%s\t%s" % (o, c))
    known = sum(len(v) for c, v in by_cause.items() if meta[c][0] == "known")
    opened = sum(len(v) for c, v in by_cause.items() if meta[c][0] == "open")
    print("total\t%d\tknown\t%d\topen\t%d" % (len(lines), known, opened))
    print("unattributed\t%d" % len(unattr))
    for o, c, m in unattr:
        print("\t%s\t%s\t%s" % (o, c, m))
    if strict and unattr:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
