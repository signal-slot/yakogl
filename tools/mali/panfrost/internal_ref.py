#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Mesa 26.2.1's arch-7 internal programs, drawn on the G31 drm-shim.

    tools/mali/panfrost/internal_ref.py <shim work dir> [--out DIR] [NAME...]

The frame shaders the arch-7 GL path builds with yakogl's own Bifrost
compile (src/shaderc/online/mali/snir/preload_bifrost.rs) are Mesa's NIR,
not GLSL: `pan_preload_get_shader` (src/gallium/drivers/panfrost/
pan_fb_preload.c:375-575) builds each and compiles it with `is_blit`. Mesa
prints them only with BIFROST_MESA_DEBUG=shaders,internal. For each program
of PROGRAMS this draws a scene that makes Mesa compile it
(tools/mali/gl_ref.py on the `--gpu g31` shim, PAN_GPU_ID=7093, as
tools/mali/panfrost/jm_ref.sh draws), finds the print whose `name:` line is
the program's, and writes, as tools/mali/bir_refs.py writes a pair's:

  <name>.fs.nir         the NIR at selection, tools/mali/nir_refs.py normalise
  <name>.fs.prera.bir   bi_print_shader after selection and the pre-RA passes
  <name>.fs.postra.bir  after register allocation
  <name>.fs.sched.bir   after scheduling
  <name>.fs.code        the program's bytes in hex, one line (no padding),
                        from the pandecode trace's program of that
                        disassembly

into tools/mali/testdata/v7/internal (or --out). The shim is a tree
`tools/mali/drm_shim_ref.sh build` made with tools/mali/mesa-drm-shim-g31.patch.
One line per program (WROTE, SAME, ERROR); exit 1 on an error, 3 on a
missing shim tree.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "tools", "mali"))
import bir_refs  # noqa: E402
import nir_refs  # noqa: E402

OUT = os.path.join(ROOT, "tools", "mali", "testdata", "v7", "internal")
TRI = [os.path.join(HERE, "tri", "pf_tri.vert"), os.path.join(HERE, "tri", "pf_tri.frag")]


def pan_blend(fmt, equation, rt=0):
    """The name Mesa gives the blend shader of render target `rt` in
    PIPE_FORMAT_<fmt> (`GENX(pan_blend_create_shader)`, pan_blend.c:807-814)."""
    return "pan_blend(rt=%d,fmt=PIPE_FORMAT_%s,nr_samples=0,equation=%s)" % (rt, fmt, equation)


# the constant colour against its inverse, and the constant of gl_test case 8
CC = "CONSTANT_COLOR,ONE_MINUS_CONSTANT_COLOR"
RGBA = "0.25,0.5,0.75,1"

# name: (Mesa's program name, the scene's gl_ref.py arguments)
PROGRAMS = {
    "preload_colour": ("pan_preload([FRAG_RESULT_DATA0;float;2D;samples=1])", ["--second-frame"]),
    "preload_colour_uint": (
        "pan_preload([FRAG_RESULT_DATA0;uint;2D;samples=1])", ["--second-frame", "--target", "rgba8ui"]
    ),
    "preload_colour_int": (
        "pan_preload([FRAG_RESULT_DATA0;int;2D;samples=1])", ["--second-frame", "--target", "rgba8i"]
    ),
    # several targets: one look-up and one BLEND a kept one
    "preload_mrt2": (
        "pan_preload([FRAG_RESULT_DATA0;float;2D;samples=1],[FRAG_RESULT_DATA1;float;2D;samples=1])",
        ["--second-frame", "--target", "rgba8,rgba8"],
    ),
    "preload_mrt4": (
        "pan_preload([FRAG_RESULT_DATA0;float;2D;samples=1],[FRAG_RESULT_DATA1;float;2D;samples=1],[FRAG_RESULT_DATA2;float;2D;samples=1],[FRAG_RESULT_DATA3;float;2D;samples=1])",
        ["--second-frame", "--target", "rgba8,rgba8,rgba8,rgba8"],
    ),
    "preload_mrt_gap": (
        "pan_preload([FRAG_RESULT_DATA0;float;2D;samples=1],[FRAG_RESULT_DATA2;float;2D;samples=1])",
        ["--second-frame", "--target", "rgba8,none,rgba8"],
    ),
    "preload_mrt_types": (
        "pan_preload([FRAG_RESULT_DATA0;uint;2D;samples=1],[FRAG_RESULT_DATA1;float;2D;samples=1],[FRAG_RESULT_DATA2;int;2D;samples=1],[FRAG_RESULT_DATA3;uint;2D;samples=1])",
        ["--second-frame", "--target", "rgba8ui,rgba8,rgba8i,rgba8ui"],
    ),
    # the second frame clears one plane, so Mesa preloads (and the trace
    # holds) only the other one's program
    "preload_depth": (
        "pan_preload([FRAG_RESULT_DEPTH;float;2D;samples=1])",
        ["--second-frame", "--depth-stencil", "--second-clear", "stencil"],
    ),
    "preload_stencil": (
        "pan_preload([FRAG_RESULT_STENCIL;uint;2D;samples=1])",
        ["--second-frame", "--depth-stencil", "--second-clear", "depth"],
    ),
    "preload_zs": (
        "pan_preload([FRAG_RESULT_DEPTH;float;2D;samples=1],[FRAG_RESULT_STENCIL;uint;2D;samples=1])",
        ["--second-frame", "--depth-stencil"],
    ),
    # blend shaders (`GENX(pan_blend_create_shader)`, pan_blend.c:798-946):
    # the equations the fixed-function unit cannot run on v7
    # (`pan_blend_can_fixed_function`, a constant whose channels differ),
    # Mesa's name as it prints it (cut at its buffer's end)
    "blend_const": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)",
        ),
        ["--blend-func", CC, "--blend-color", RGBA],
    ),
    "blend_const_alpha_mix": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=const_alpha,dst_factor=-const_color);"
            "A(func=add,src_factor=const_alpha,dst_factor=-const_color)",
        ),
        ["--blend-func", "CONSTANT_ALPHA,ONE_MINUS_CONSTANT_COLOR", "--blend-color", "0.1,0.2,0.3,0.6"],
    ),
    "blend_saturate": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=src_alpha_sat,dst_factor=one);"
            "A(func=add,src_factor=src_alpha_sat,dst_factor=one)",
        ),
        ["--blend-func", "SRC_ALPHA_SATURATE,ONE"],
    ),
    "blend_src_dst_alpha": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=src_alpha,dst_factor=dst_alpha);"
            "A(func=add,src_factor=src_alpha,dst_factor=dst_alpha)",
        ),
        ["--blend-func", "SRC_ALPHA,DST_ALPHA"],
    ),
    "blend_const_mask": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)",
        ),
        ["--blend-func", CC, "--blend-color", RGBA, "--color-mask", "1,0,1,1"],
    ),
    "blend_const_565": (
        pan_blend(
            "B5G6R5_UNORM",
            "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)",
        ),
        ["--target", "rgb565", "--blend-func", CC, "--blend-color", RGBA],
    ),
    "blend_const_xrgb": (
        pan_blend(
            "B8G8R8X8_UNORM",
            "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)",
        ),
        ["--target", "xrgb8888", "--blend-func", CC, "--blend-color", RGBA],
    ),
    "blend_const_srgb": (
        pan_blend(
            "R8G8B8A8_SRGB",
            "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)",
        ),
        ["--target", "srgb8_alpha8", "--blend-func", CC, "--blend-color", RGBA],
    ),
    # a target no fixed-function unit blends (raw in the tile buffer): every
    # blend and every colour mask is a shader's
    "blend_alpha_rgba16f": (
        pan_blend("R16G16B16A16_FLOAT", "RGB(func=add,src_factor=src_alpha,dst_factor=-src_alpha);"
            "A(func=add,src_factor=src_alpha,dst_factor=-src_alpha)"),
        ["--target", "rgba16f", "--blend-func", "SRC_ALPHA,ONE_MINUS_SRC_ALPHA"],
    ),
    "blend_alpha_r16f": (
        pan_blend("R16_FLOAT", "RGB(func=add,src_factor=src_alpha,dst_factor=-src_alpha);"
            "A(func=add,src_factor=src_alpha,dst_factor=-src_alpha)"),
        ["--target", "r16f", "--blend-func", "SRC_ALPHA,ONE_MINUS_SRC_ALPHA"],
    ),
    "blend_dst_alpha_rg16f": (
        pan_blend("R16G16_FLOAT", "RGB(func=add,src_factor=dst_alpha,dst_factor=one);"
            "A(func=add,src_factor=dst_alpha,dst_factor=one)"),
        ["--target", "rg16f", "--blend-func", "DST_ALPHA,ONE"],
    ),
    "blend_mask_rgba16f": (
        pan_blend("R16G16B16A16_FLOAT", "replace(RB)"),
        ["--target", "rgba16f", "--color-mask", "1,0,1,0"],
    ),
    "blend_const_rgb10a2": (
        pan_blend("R10G10B10A2_UNORM", "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=const_color,dst_factor=-const_color)"),
        ["--target", "rgb10_a2", "--blend-func", CC, "--blend-color", RGBA],
    ),
    "blend_mask_r8ui": (
        pan_blend("R8_UINT", "replace(GBA)"),
        ["--target", "r8ui", "--color-mask", "0,1,1,1"],
    ),
    "blend_mask_rg8i": (
        pan_blend("R8G8_SINT", "replace(RBA)"),
        ["--target", "rg8i", "--color-mask", "1,0,1,1"],
    ),
    "blend_mask_rgba8ui": (
        pan_blend("R8G8B8A8_UINT", "replace(RB)"),
        ["--target", "rgba8ui", "--color-mask", "1,0,1,0"],
    ),
    "blend_mask_rgba8i": (
        pan_blend("R8G8B8A8_SINT", "replace(GA)"),
        ["--target", "rgba8i", "--color-mask", "0,1,0,1"],
    ),
    "blend_mask_rg16ui": (
        pan_blend("R16G16_UINT", "replace(GBA)"),
        ["--target", "rg16ui", "--color-mask", "0,1,1,1"],
    ),
    "blend_mask_rgba16i": (
        pan_blend("R16G16B16A16_SINT", "replace(RB)"),
        ["--target", "rgba16i", "--color-mask", "1,0,1,0"],
    ),
    "blend_mask_r32ui": (
        pan_blend("R32_UINT", "replace(GBA)"),
        ["--target", "r32ui", "--color-mask", "0,1,1,1"],
    ),
    "blend_mask_rg32i": (
        pan_blend("R32G32_SINT", "replace(RBA)"),
        ["--target", "rg32i", "--color-mask", "1,0,1,1"],
    ),
    "blend_mask_rgba32ui": (
        pan_blend("R32G32B32A32_UINT", "replace(RB)"),
        ["--target", "rgba32ui", "--color-mask", "1,0,1,0"],
    ),
    "blend_mask_rgba32i": (
        pan_blend("R32G32B32A32_SINT", "replace(GA)"),
        ["--target", "rgba32i", "--color-mask", "0,1,0,1"],
    ),
    "blend_mask_rgb10a2ui": (
        pan_blend("R10G10B10A2_UINT", "replace(RB)"),
        ["--target", "rgb10_a2ui", "--color-mask", "1,0,1,0"],
    ),
    "blend_sub_alpha": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=sub,src_factor=src_alpha,dst_factor=dst_alpha);"
            "A(func=sub,src_factor=src_alpha,dst_factor=dst_alpha)",
        ),
        ["--blend-func", "SRC_ALPHA,DST_ALPHA", "--blend-equation", "FUNC_SUBTRACT"],
    ),
    "blend_rsub_const": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=reverse_sub,src_factor=const_color,dst_factor=-const_color);"
            "A(func=reverse_sub,src_factor=const_color,dst_factor=-cons",
        ),
        ["--blend-func", CC, "--blend-equation", "FUNC_REVERSE_SUBTRACT", "--blend-color", RGBA],
    ),
    "blend_separate_const": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=const_color,dst_factor=-const_color);"
            "A(func=add,src_factor=one,dst_factor=-one)",
        ),
        ["--blend-func", CC + ",ONE,ZERO", "--blend-color", RGBA],
    ),
    "blend_separate_equation": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=reverse_sub,src_factor=src_alpha_sat,dst_factor=-src_color);"
            "A(func=sub,src_factor=one,dst_factor=one)",
        ),
        [
            "--blend-func", "SRC_ALPHA_SATURATE,ONE_MINUS_SRC_COLOR,ONE,ONE",
            "--blend-equation", "FUNC_REVERSE_SUBTRACT,FUNC_SUBTRACT",
        ],
    ),
    # gl_test case 190's third and fourth columns, and MAX
    "blend_min_add": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=min,src_factor=one,dst_factor=one);"
            "A(func=add,src_factor=src_alpha,dst_factor=-src_alpha)",
        ),
        ["--blend-func", "SRC_ALPHA,ONE_MINUS_SRC_ALPHA", "--blend-equation", "MIN,FUNC_ADD"],
    ),
    "blend_inv_dst_alpha": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=-dst_alpha,dst_factor=-src_alpha);"
            "A(func=add,src_factor=one,dst_factor=-one)",
        ),
        ["--blend-func", "ONE_MINUS_DST_ALPHA,ONE_MINUS_SRC_ALPHA,ONE,ZERO"],
    ),
    # targets past the first: v7's fixed function has no blend constant there
    # (`pan_blend_supports_constant`), and the program names its target
    "blend_const_alpha_rt1": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=add,src_factor=const_alpha,dst_factor=-const_alpha);"
            "A(func=add,src_factor=const_alpha,dst_factor=-const_alpha)",
            1,
        ),
        ["--target", "rgba8,rgba8", "--blend-func", "CONSTANT_ALPHA,ONE_MINUS_CONSTANT_ALPHA", "--blend-color",
         "0,0,0,0.5"],
    ),
    "blend_mask_rgba8ui_rt3": (
        pan_blend("R8G8B8A8_UINT", "replace(RB)", 3),
        ["--target", "rgba8,rgba8,rgba8,rgba8ui", "--color-mask", "1,0,1,0"],
    ),
    "blend_max": (
        pan_blend(
            "R8G8B8A8_UNORM",
            "RGB(func=max,src_factor=one,dst_factor=one);"
            "A(func=max,src_factor=one,dst_factor=one)",
        ),
        ["--blend-func", "ONE,ONE", "--blend-equation", "MAX"],
    ),
}


class RefError(Exception):
    pass


def lib_dir(work):
    for d in (os.path.join(work, "inst", "lib64"),):
        if os.path.isfile(os.path.join(d, "libpanfrost_noop_drm_shim.so")):
            return d
    arch = subprocess.run(["gcc", "-dumpmachine"], capture_output=True, text=True).stdout.strip()
    d = os.path.join(work, "inst", "lib", arch)
    return d if os.path.isfile(os.path.join(d, "libpanfrost_noop_drm_shim.so")) else None


def draw(inst, args, tmp):
    """(stderr lines, trace path) of one scene."""
    trace = os.path.join(tmp, "t.trace")
    env = dict(os.environ, LD_PRELOAD=os.path.join(inst, "libpanfrost_noop_drm_shim.so"), LD_LIBRARY_PATH=inst,
               PAN_GPU_ID="7093", MESA_LOADER_DRIVER_OVERRIDE="panfrost", MESA_SHADER_CACHE_DISABLE="true",
               BIFROST_MESA_DEBUG="shaders,internal", PAN_MESA_DEBUG="linear,nocrc,trace,dump",
               PANDECODE_DUMP_FILE=trace)
    r = subprocess.run(["python3", "-I", "-u", os.path.join(ROOT, "tools", "mali", "gl_ref.py"), inst] + TRI + args,
                       capture_output=True, text=True, env=env, cwd=tmp)
    if r.returncode != 0:
        raise RefError("the draw %s failed: %s" % (" ".join(args), r.stderr.strip().split("\n")[-1]))
    parts = sorted(p for p in os.listdir(tmp) if p.startswith("t.trace."))
    if not parts:
        raise RefError("the draw %s wrote no trace" % " ".join(args))
    whole = os.path.join(tmp, "whole.trace")
    with open(whole, "w") as out:
        for p in parts:
            with open(os.path.join(tmp, p), errors="replace") as f:
                out.write(f.read())
    return r.stderr.split("\n"), whole


def chunk_of(lines, program):
    """The lines of the print of `program` (its `shader:` line to the next),
    without Mesa's own `MESA: ` log lines (the trace file's name, printed
    when a program compiled at a draw is followed by the draw's dump) and
    pandecode's `XXX: ` ones (a preload of several textures counts as many
    samplers where Mesa allocates one)."""
    lines = [l for l in lines if not l.startswith(("MESA: ", "XXX: "))]
    starts = [i for i, l in enumerate(lines) if l.startswith("shader: MESA_SHADER_")]
    found = []
    for k, s in enumerate(starts):
        end = starts[k + 1] if k + 1 < len(starts) else len(lines)
        if "name: %s" % program in lines[s:s + 3]:
            found.append(lines[s:end])
    if len(found) != 1:
        raise RefError("%d prints of %s, 1 expected" % (len(found), program))
    return found[0]


def files_of(chunk, trace, program):
    """The files of a program's prints. The code comes from the trace, where
    pandecode disassembles the blend shader of render target 0 alone (its
    `rt_count` is 1 for a tiler job, decode_jm.c): one of another target has
    its NIR and its three BIR prints, no `.fs.code`."""
    dumps = nir_refs.cut_dumps(chunk)
    if len(dumps) != 1:
        raise RefError("%d NIR prints in the program's chunk" % len(dumps))
    prera, postra, sched, disasm = bir_refs.cut_prints(chunk)
    files = {
        "fs.nir": nir_refs.normalise(dumps[0][1]),
        "fs.prera.bir": prera,
        "fs.postra.bir": postra,
        "fs.sched.bir": sched,
    }
    if not program.startswith("pan_blend(") or program.startswith("pan_blend(rt=0,"):
        files["fs.code"] = bir_refs.program_bytes(trace, disasm).hex() + "\n"
    return files


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__)
        return 0 if argv else 2
    work, rest = argv[0], argv[1:]
    out_dir = OUT
    if rest[:1] == ["--out"]:
        if len(rest) < 2:
            print(__doc__, file=sys.stderr)
            return 2
        out_dir, rest = os.path.abspath(rest[1]), rest[2:]
    names = rest or list(PROGRAMS)
    if any(n not in PROGRAMS for n in names):
        print("internal_ref: no program %s" % [n for n in names if n not in PROGRAMS][0], file=sys.stderr)
        return 2
    inst = lib_dir(work)
    if inst is None:
        print("internal_ref: MISSING shim tree: %s has no drm-shim build" % work)
        return 3
    os.makedirs(out_dir, exist_ok=True)
    fail = 0
    scenes = {}
    with tempfile.TemporaryDirectory(prefix="internal_ref.", dir=os.path.join(ROOT, "build")) as tmp:
        for name in names:
            program, args = PROGRAMS[name]
            try:
                key = tuple(args)
                if key not in scenes:
                    d = os.path.join(tmp, "s%d" % len(scenes))
                    os.makedirs(d)
                    scenes[key] = draw(inst, args, d)
                lines, trace = scenes[key]
                files = files_of(chunk_of(lines, program), trace, program)
            except (RefError, bir_refs.BirError, nir_refs.DumpError, OSError) as e:
                print("ERROR %s %s" % (name, e))
                fail = 1
                continue
            changed = False
            for suffix, text in files.items():
                path = os.path.join(out_dir, "%s.%s" % (name, suffix))
                old = open(path).read() if os.path.isfile(path) else None
                if old != text:
                    with open(path, "w") as f:
                        f.write(text)
                    changed = True
            print("%s %s" % ("WROTE" if changed else "SAME", name))
    return fail


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
