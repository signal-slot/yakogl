// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! rpi5_tiled_target's one program through our V3D 7.1 online compiler
//! (`chain71::compile_program71`, Prim::Triangles, TARGET71), written as one
//! C header for the probe. Built and run by gen_shaders.sh as a throwaway
//! crate that depends on yakogl; not part of the workspace.
//!
//!   gen_shaders <shaders dir> <out header>
//!
//! A program the compiler refuses ends the run with the refusal's name: the
//! probe then has no header to build with, never a stale one.
//! So does a fragment shader that does not draw src/tiled_core.c's pattern in
//! the 7.1 interpreter (check_pattern).

use std::fmt::Write;

use yakogl::shaderc::online::ir::{IoKind, Module};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::v3d::chain::{attribute_locations, Prim};
use yakogl::shaderc::online::v3d::chain71::{compile_program71, Code71, V3dProgram71, VsProg71, TARGET71};
use yakogl::shaderc::online::v3d::qpu_ffi::Gen;
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, LANES};
use yakogl::shaderc::online::{lower, store};

/// (C name, vertex source file, fragment source file, attribute names in
/// record order)
const PROGRAMS: [(&str, &str, &str, [&str; 1]); 1] = [("pattern", "pattern.vert", "pattern.frag", ["a_pos"])];

fn code(o: &mut String, p: &str, stage: &str, c: &Code71<'_>) {
    writeln!(o, "static const uint64_t rpi5_tiled_{p}_{stage}_code[{}] = {{", c.words.len()).unwrap();
    for w in c.words {
        writeln!(o, "\t0x{w:016x}ull,").unwrap();
    }
    writeln!(o, "}};").unwrap();
    writeln!(o, "static const struct v3d_uniform rpi5_tiled_{p}_{stage}_uniforms[{}] = {{", c.uniforms.len().max(1))
        .unwrap();
    for u in c.uniforms {
        writeln!(o, "\t{{ {}u, 0x{:08x}u }},", u.contents, u.data).unwrap();
    }
    if c.uniforms.is_empty() {
        writeln!(o, "\t{{ 0u, 0u }}, /* none: num_uniforms is 0 */").unwrap();
    }
    writeln!(o, "}};").unwrap();
}

fn vs_prog(o: &mut String, p: &str, stage: &str, v: &VsProg71<'_>) {
    assert!(!v.writes_psiz, "{p} {stage}: writes gl_PointSize");
    let sizes: Vec<String> = v.vattr_sizes.iter().map(|s| s.to_string()).collect();
    writeln!(
        o,
        "static const struct v3d_vs_prog rpi5_tiled_{p}_{stage} = {{\n\t.threads = {},\n\t.single_seg = {},\n\
         \t.vpm_input_size = {},\n\t.vpm_output_size = {},\n\t.separate_segments = {},\n\t.vcm_cache_size = {},\n\
         \t.uses_vid = {},\n\t.uses_iid = {},\n\t.uses_biid = {},\n\t.vattr_sizes = {{ {} }},\n\
         \t.uniforms = rpi5_tiled_{p}_{stage}_uniforms,\n\t.num_uniforms = {},\n}};",
        v.threads,
        v.single_seg,
        v.vpm_input_size,
        v.vpm_output_size,
        v.separate_segments,
        v.vcm_cache_size,
        v.uses_vid,
        v.uses_iid,
        v.uses_biid,
        sizes.join(", "),
        v.code.uniforms.len()
    )
    .unwrap();
}

fn program(o: &mut String, name: &str, attrs: &[&str; 1], p: &V3dProgram71<'_>, vs: &Module<'_>) {
    let u = name.to_uppercase();
    writeln!(o, "\n/* ---- {name} ---- */").unwrap();
    code(o, name, "fs", &p.fs.code);
    code(o, name, "vs", &p.vs.code);
    code(o, name, "cs", &p.cs.code);
    let f = &p.fs;
    assert_eq!((f.flat_shade_flags_hi, f.noperspective_flags_hi, f.centroid_flags_hi), (0, 0, 0), "{name}");
    assert_eq!(f.rt_mask, 1, "{name}: the FS writes RT0 only");
    writeln!(
        o,
        "static const struct v3d_fs_prog rpi5_tiled_{name}_fs = {{\n\t.threads = {},\n\t.single_seg = {},\n\
         \t.num_inputs = {},\n\t.flat_shade_flags = 0x{:x},\n\t.noperspective_flags = 0x{:x},\n\
         \t.centroid_flags = 0x{:x},\n\t.writes_z = {},\n\t.disable_ez = {},\n\t.uses_center_w = {},\n\
         \t.lock_scoreboard_on_first_thrsw = {},\n\t.uses_implicit_point_line_varyings = {},\n\
         \t.uses_pid = {},\n\t.uniforms = rpi5_tiled_{name}_fs_uniforms,\n\t.num_uniforms = {},\n}};",
        f.threads,
        f.single_seg,
        f.num_inputs,
        f.flat_shade_flags,
        f.noperspective_flags,
        f.centroid_flags,
        f.writes_z,
        f.disable_ez,
        f.uses_center_w,
        f.lock_scoreboard_on_first_thrsw,
        f.uses_implicit_point_line_varyings,
        f.uses_pid,
        f.code.uniforms.len()
    )
    .unwrap();
    vs_prog(o, name, "vs", &p.vs);
    vs_prog(o, name, "cs", &p.cs);
    /* the attribute records in the order the probe gives them: each name's
     * one record (no matrix attributes here) must be record i */
    let decls: Vec<_> = vs.inputs.iter().filter(|d| d.kind == IoKind::Attribute).collect();
    assert_eq!(decls.len(), attrs.len(), "{name}: attributes");
    for (i, want) in attrs.iter().enumerate() {
        let d = decls.iter().find(|d| d.name == *want).unwrap_or_else(|| panic!("{name}: no attribute {want}"));
        assert_eq!(attribute_locations(d.gl_type), 1, "{name} {want}");
        let rec = p.attributes.iter().find(|e| e.0 == d.location).and_then(|e| e.1);
        assert_eq!(rec, Some(i as u8), "{name} {want}: record {rec:?}, the probe gives it record {i}");
    }
    writeln!(o, "#define RPI5_TILED_{u}_ATTRS {}u /* records: {} */", attrs.len(), attrs.join(", ")).unwrap();
}

/// The fragment shader, run by the compiler's 7.1 interpreter at pixels of
/// every part of the probe's largest target: what an RGBA8 target stores of
/// its colour must be src/tiled_core.c's tiled_pattern(x, y, tag).
fn check_pattern(c: &Code71<'_>, threads: u32) {
    let byte = |half: u32| {
        /* an IEEE half in 0..1, as the TLB holds it */
        let (e, m) = ((half >> 10) & 0x1f, half & 0x3ff);
        assert_eq!(half >> 15, 0, "a negative colour");
        let v = if e == 0 { m as f32 / 16_777_216.0 } else { (1024 + m) as f32 * 2f32.powi(e as i32 - 25) };
        (v * 255.0).round() as u32
    };
    for first in (0..1600 * 1200).step_by(61 * LANES) {
        for tag in [0xffu32, 0x77] {
            let at = |l: usize| (((first + l * 61) % 1600) as u32, ((first + l * 61) / 1600 % 1200) as u32);
            let uniforms: Vec<u32> = c
                .uniforms
                .iter()
                .map(|u| match (u.contents, u.data) {
                    (0, v) => v,
                    (1, 0) => (tag as f32 / 255.0).to_bits(),
                    (0x10000, 0) => 1.0f32.to_bits(), /* y scale and offset, not flipped */
                    (0x10001, 0) => 0.0f32.to_bits(),
                    o => panic!("a uniform the probe does not give: {o:?}"),
                })
                .collect();
            let one = [1.0f32.to_bits(); LANES];
            let inputs = Inputs::Fragment(Box::new(FsInputs {
                w: one,
                w_centroid: one,
                z: [0; LANES],
                x: core::array::from_fn(|l| (at(l).0 as f32 + 0.5).to_bits()), /* pixel centres */
                y: core::array::from_fn(|l| (at(l).1 as f32 + 0.5).to_bits()),
                back_facing: [false; LANES],
                varyings: Vec::new(),
            }));
            let env = Env { threads, ..Env::default() };
            let o = sim::run_gen(Gen::V71, c.words, &uniforms, &inputs, &env).unwrap_or_else(|e| panic!("sim: {e}"));
            assert_eq!(o.tlb.len(), 2, "two words of two halves");
            for l in 0..LANES {
                let (x, y) = at(l);
                let w = |i: usize| o.tlb[i].value[l].expect("a colour");
                let got = [w(0) & 0xffff, w(0) >> 16, w(1) & 0xffff, w(1) >> 16].map(byte);
                assert_eq!(got, [x & 0xff, y & 0xff, x >> 8 | (y >> 8) << 4, tag], "pixel {x},{y}");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert_eq!(args.len(), 3, "usage: gen_shaders <shaders dir> <out header>");
    let dir = &args[1];
    let mut o = String::new();
    for line in [
        "/* SPDX-License-Identifier: Apache-2.0 */",
        "/* SPDX-FileCopyrightText: 2026 Signal Slot, Inc. */",
        "/*",
        " * GENERATED by tools/probes/rpi_5/rpi5_tiled_target/gen/gen_shaders.sh: do not edit.",
        " * rpi5_tiled_target's program (shaders/pattern.*) compiled by our",
        " * V3D 7.1 online compiler (src/shaderc/online/v3d/chain71.rs",
        " * compile_program71, triangles, VPM 65536) for the Raspberry Pi 5's",
        " * V3D 7.1.10. Uniform contents are Mesa's quniform_contents, and",
        " * v3d_frame.h's own for gl_FragCoord.y. Code addresses are 0: the probe",
        " * places the code. One translation unit includes this header.",
        " */",
        "#ifndef RPI5_TILED_SHADERS_OURS_H",
        "#define RPI5_TILED_SHADERS_OURS_H",
        "",
        "#include <stdint.h>",
        "",
        "#include \"v3d_frame.h\"",
    ] {
        o.push_str(line);
        o.push('\n');
    }
    for (name, vsf, fsf, attrs) in PROGRAMS {
        let vs_src = std::fs::read_to_string(format!("{dir}/{vsf}")).unwrap_or_else(|e| panic!("{vsf}: {e}"));
        let fs_src = std::fs::read_to_string(format!("{dir}/{fsf}")).unwrap_or_else(|e| panic!("{fsf}: {e}"));
        let ok = store::with_scratch(|a| {
            let v = lower::compile_to_ir(a, Stage::Vertex, a.alloc_str(&vs_src).unwrap())
                .unwrap_or_else(|e| panic!("{name} vertex shader: {}", e.msg));
            let f = lower::compile_to_ir(a, Stage::Fragment, a.alloc_str(&fs_src).unwrap())
                .unwrap_or_else(|e| panic!("{name} fragment shader: {}", e.msg));
            let v = &a.alloc_filled(1, v.module).unwrap()[0];
            let f = &a.alloc_filled(1, f.module).unwrap()[0];
            match compile_program71(v, f, Prim::Triangles, TARGET71, a) {
                Ok(p) => {
                    check_pattern(&p.fs.code, p.fs.threads as u32);
                    program(&mut o, name, &attrs, &p, v);
                    true
                }
                Err(e) => {
                    eprintln!("gen_shaders: {name}: our 7.1 compiler refused it: {e:?}");
                    false
                }
            }
        })
        .expect("scratch");
        if !ok {
            std::process::exit(1);
        }
    }
    o.push_str("\n#endif\n");
    std::fs::write(&args[2], o).unwrap_or_else(|e| panic!("{}: {e}", args[2]));
}
