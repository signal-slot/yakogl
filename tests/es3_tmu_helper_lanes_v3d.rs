// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D: a fragment texture look-up whose result a helper lane needs runs in
//! the helper lanes (RC8 cause C, plan #592 item fix-tmu-helper-lanes).
//!
//! dEQP-GLES3 `shaders.derivate.{dfdx,dfdy,fwidth}.texture.*` (`basic`,
//! `float_*`, `msaa4`) failed on the reTerminal at 1x and at 4x while
//! every derivative of a varying passed: the reTerminal msaa slices
//! `tools/cts/log/*-reterminal-gles3-eb7a9fcd-msaa*` (rt-msaa-run2) and
//! the 1x slices `2026-12-12-reterminal-gles3-84bc7a3e-rows32-47` and
//! `2026-12-14-pi4-gles3-e75391c8-fixed-a`. select.rs set TMU config
//! parameter 1's "per-pixel mask enable" (bit 2, v3d_packet.xml) on every
//! fragment look-up. With it the TMU returns no texel data to a lane the
//! primitive does not cover, so the derivative of a look-up in a quad on a
//! triangle's edge read garbage. Mesa sets the bit only for a look-up that
//! may skip helper lanes (`per_pixel_mask_enable = stage != FRAGMENT ||
//! skip_helpers`, v3d_tex.c:317-320; nir_opt_load_skip_helpers with
//! `no_add_divergence`, vir.c:2081-2091), and so now does prepare.rs
//! `skip_helpers`.
//!
//! What this file pins:
//!
//! - (a) the dEQP fragment shader `FUNC(texture(u_sampler, v_coord)) *
//!   u_scale + u_bias` gets P1 0x0 (mediump, the 16-bit output) and 0x1
//!   (highp on a 32-bit texture, the `ret32` key), Mesa's words from
//!   `v3d_shc` (Mesa 26.2.1);
//! - (b) a fragment look-up only the output reads keeps 0x4, and so does
//!   a vertex look-up; a look-up at a uniform coordinate, one whose result
//!   is another look-up's coordinate, and one a `discard` reads get 0x0
//!   (tools/v3d/pin-shaders and tests/v3d_sim_mesa.rs compare these with
//!   Mesa's fixture words too), at V3D 4.2 and, for the shapes the 7.1
//!   back end compiles, at V3D 7.1;
//! - (c) on the QPU interpreter, with the quad layout it assumes
//!   (`Env::quads`) and quads that have helper lanes (`Env::helpers`),
//!   dFdx, dFdy and fwidth of the look-up give the texel differences in
//!   every covered lane;
//! - (d) the same program with bit 2 forced back on gives undefined values
//!   in covered lanes of those quads: the model detects the defect.
//!
//! The interpreter's model of the mask (no data to a helper lane) follows
//! Mesa's code and the field's name; the board run of the derivate rows
//! settles it.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", feature = "host-test"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::texref::Texture;
use yakogl::shaderc::online::v3d::chain::{compile_program_keyed, Prim, Target, V3dProgram};
use yakogl::shaderc::online::v3d::chain71::{compile_program71_keyed, TARGET71};
use yakogl::shaderc::online::v3d::sim::{self, Env, FsInputs, Inputs, LANES};
use yakogl::shaderc::online::{lower, sema};
use yakogl::shaderc::LodKey;

/// The Raspberry Pi 4's VPM (tests/v3d_sim_mesa.rs TARGET).
const TARGET: Target = Target { vpm_size: 65536 };

/// QUNIFORM_TMU_CONFIG_P1 (select.rs).
const P1: u32 = 41;

/// genVertexSource(TYPE_FLOAT_VEC2, PRECISION_HIGHP) of
/// es3fShaderDerivateTests.cpp.
const VS: &str = "#version 300 es\n\
                  in highp vec4 a_position;\n\
                  in highp vec2 a_coord;\n\
                  out highp vec2 v_coord;\n\
                  void main (void)\n\
                  {\n    gl_Position = a_position;\n    v_coord = a_coord;\n}\n";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Func {
    Dfdx,
    Dfdy,
    Fwidth,
}

/// TextureDerivateCase::init's fragment template for a vec4 of precision
/// `p`.
fn fragment(func: Func, p: &str) -> String {
    let f = match func {
        Func::Dfdx => "dFdx",
        Func::Dfdy => "dFdy",
        Func::Fwidth => "fwidth",
    };
    format!(
        "#version 300 es\n\
         in highp vec2 v_coord;\n\
         layout(location = 0) out {p} vec4 o_color;\n\
         uniform {p} sampler2D u_sampler;\n\
         uniform {p} vec4 u_scale;\n\
         uniform {p} vec4 u_bias;\n\
         void main (void)\n\
         {{\n    {p} vec4 tex = texture(u_sampler, v_coord);\n    \
         {p} vec4 res = {f}(tex) * u_scale + u_bias;\n    \
         o_color = res;\n}}\n"
    )
}

/// The key of a draw whose sampler binding 0 is a 32-bit texture
/// (RGBA32F: Mesa's return size 32).
const RET32: LodKey = LodKey { ret32: 1, ..LodKey::NONE };

/// `vs` + `fs` compiled at V3D 4.2 with the fragment key, handed to `f`.
fn with_program(vs: &str, fs: &str, fs_key: LodKey, f: impl FnOnce(&V3dProgram<'_>)) {
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let vs = a.alloc_str(vs).expect("arena");
    let fs = a.alloc_str(fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs).map_err(|e| e.msg.to_string()).expect("the VS lowers");
    let fr = lower::compile_to_ir(&a, sema::Stage::Fragment, fs).map_err(|e| e.msg.to_string()).expect("the FS lowers");
    let p = compile_program_keyed(&v.module, &fr.module, Prim::Triangles, TARGET, LodKey::NONE, fs_key, &a)
        .expect("the program compiles");
    f(&p);
}

/// The P1 words of a uniform stream, in order.
fn p1_words(u: &[yakogl::shaderc::online::v3d::select::Uniform]) -> Vec<u32> {
    u.iter().filter(|u| u.contents == P1).map(|u| u.data).collect()
}

/// (fragment P1 words, vertex P1 words) at V3D 4.2.
fn p1_of(vs: &str, fs: &str, fs_key: LodKey) -> (Vec<u32>, Vec<u32>) {
    let mut out = (Vec::new(), Vec::new());
    with_program(vs, fs, fs_key, |p| out = (p1_words(p.fs.code.uniforms), p1_words(p.vs.code.uniforms)));
    out
}

/// The fragment P1 words at V3D 7.1.
fn p1_of_71(vs: &str, fs: &str, fs_key: LodKey) -> Vec<u32> {
    let mut mem = vec![0u8; 16 << 20];
    let a = Arena::new(&mut mem);
    let vs = a.alloc_str(vs).expect("arena");
    let fs = a.alloc_str(fs).expect("arena");
    let v = lower::compile_to_ir(&a, sema::Stage::Vertex, vs).map_err(|e| e.msg.to_string()).expect("the VS lowers");
    let fr = lower::compile_to_ir(&a, sema::Stage::Fragment, fs).map_err(|e| e.msg.to_string()).expect("the FS lowers");
    let v = &a.alloc_filled(1, v.module).expect("arena")[0];
    let fr = &a.alloc_filled(1, fr.module).expect("arena")[0];
    let p = compile_program71_keyed(v, fr, Prim::Triangles, TARGET71, LodKey::NONE, fs_key, &a)
        .unwrap_or_else(|e| panic!("the 7.1 program compiles: {e:?}"));
    p1_words(p.fs.code.uniforms)
}

#[test]
fn a_lookup_a_derivative_reads_has_mesas_p1_words() {
    for func in [Func::Dfdx, Func::Dfdy, Func::Fwidth] {
        /* mediump: the 16-bit output, Mesa's P1 0x00000000 */
        let fs = fragment(func, "mediump");
        assert_eq!(p1_of(VS, &fs, LodKey::NONE).0, [0x0], "{func:?} mediump");
        /* highp on RGBA32F: Mesa's P1 0x00000001 (`v3d_shc --fs-ret32 1`) */
        let fs = fragment(func, "highp");
        assert_eq!(p1_of(VS, &fs, RET32).0, [0x1], "{func:?} highp ret32");
    }
}

/// A look-up only the output reads (Mesa's es100/textured: 41:0x00000004).
const FS_PLAIN: &str = "#version 300 es\n\
                        precision mediump float;\n\
                        in highp vec2 v_coord;\n\
                        uniform sampler2D u_sampler;\n\
                        layout(location = 0) out vec4 o_color;\n\
                        void main() { o_color = texture(u_sampler, v_coord); }\n";

/// A vertex look-up, and a fragment shader that passes its result on.
const VS_TEX: &str = "#version 300 es\n\
                      in highp vec4 a_position;\n\
                      uniform highp sampler2D u_vtex;\n\
                      out highp vec4 v_color;\n\
                      void main() { v_color = textureLod(u_vtex, a_position.xy, 0.0); gl_Position = a_position; }\n";
const FS_PASS: &str = "#version 300 es\n\
                       precision mediump float;\n\
                       in highp vec4 v_color;\n\
                       layout(location = 0) out vec4 o_color;\n\
                       void main() { o_color = v_color; }\n";

/// At a uniform coordinate: never skips helpers (`no_add_divergence`).
const FS_UNIFORM: &str = "#version 300 es\n\
                          precision mediump float;\n\
                          in highp vec2 v_coord;\n\
                          uniform sampler2D u_sampler;\n\
                          uniform highp vec2 u_at;\n\
                          layout(location = 0) out vec4 o_color;\n\
                          void main() { o_color = texture(u_sampler, u_at) + vec4(v_coord, 0.0, 0.0); }\n";

/// A dependent read: the first look-up is the coordinate of a look-up at
/// an implicit level (clear), the second only the output reads (set).
const FS_DEPENDENT: &str = "#version 300 es\n\
                            precision mediump float;\n\
                            in highp vec2 v_coord;\n\
                            uniform sampler2D u_a;\n\
                            uniform sampler2D u_b;\n\
                            layout(location = 0) out vec4 o_color;\n\
                            void main() { o_color = texture(u_a, texture(u_b, v_coord).xy); }\n";

/// The same, at an explicit level: the TMU takes no level from the quad,
/// so neither look-up needs helper lanes.
const FS_DEPENDENT_LOD: &str = "#version 300 es\n\
                                precision mediump float;\n\
                                in highp vec2 v_coord;\n\
                                uniform sampler2D u_a;\n\
                                uniform sampler2D u_b;\n\
                                layout(location = 0) out vec4 o_color;\n\
                                void main() { o_color = textureLod(u_a, texture(u_b, v_coord).xy, 0.0); }\n";

/// A look-up a discard reads (v3d's GLSL `discard` is terminate_if, whose
/// condition needs helper lanes).
const FS_DISCARD: &str = "#version 300 es\n\
                          precision mediump float;\n\
                          in highp vec2 v_coord;\n\
                          uniform sampler2D u_sampler;\n\
                          layout(location = 0) out vec4 o_color;\n\
                          void main() {\n\
                              if (texture(u_sampler, v_coord).r < 0.5) discard;\n\
                              o_color = vec4(v_coord, 0.0, 1.0);\n\
                          }\n";

#[test]
fn a_lookup_no_helper_lane_needs_keeps_the_per_pixel_mask() {
    assert_eq!(p1_of(VS, FS_PLAIN, LodKey::NONE).0, [0x4], "a fragment look-up only the output reads");
    assert_eq!(p1_of(VS_TEX, FS_PASS, LodKey::NONE), (vec![], vec![0x4]), "a vertex look-up");
    assert_eq!(p1_of(VS, FS_UNIFORM, LodKey::NONE).0, [0x0], "a look-up at a uniform coordinate");
    /* the binding P1 bits 24..31 name: u_a 0, u_b 1 (declaration order) */
    let dep = p1_of(VS, FS_DEPENDENT, LodKey::NONE).0;
    assert_eq!(dep, [0x0100_0000, 0x4], "a dependent read: u_b's result is u_a's coordinate");
    let dep = p1_of(VS, FS_DEPENDENT_LOD, LodKey::NONE).0;
    assert_eq!(dep, [0x0100_0004, 0x4], "a dependent read at an explicit level");
    assert_eq!(p1_of(VS, FS_DISCARD, LodKey::NONE).0, [0x0], "a look-up a discard reads");
}

/// V3D 7.1 (the Pi 5) selects through the same select.rs operations, so it
/// takes the same rule. The derivate shaders of
/// [`a_lookup_a_derivative_reads_has_mesas_p1_words`] do not compile at 7.1
/// yet (its scheduler refuses an FDX word, `NotReproducedByMesa`, with or
/// without this change); the shapes that compile pin the words there.
#[test]
fn v3d_7_1_takes_the_same_p1_words() {
    assert_eq!(p1_of_71(VS, FS_PLAIN, LodKey::NONE), [0x4], "a fragment look-up only the output reads");
    assert_eq!(p1_of_71(VS, FS_UNIFORM, LodKey::NONE), [0x0], "a look-up at a uniform coordinate");
    assert_eq!(p1_of_71(VS, FS_DEPENDENT, LodKey::NONE), [0x0100_0000, 0x4], "a dependent read");
    assert_eq!(p1_of_71(VS, FS_DISCARD, LodKey::NONE), [0x0], "a look-up a discard reads");
}

/// The texture: 8x8, NEAREST, texel (i, j) = (i, 2j, i + j, -i), exact in
/// f16 and f32, so each derivative is a whole number per channel.
const N: u32 = 8;

fn texel(i: u32, j: u32) -> [f32; 4] {
    [i as f32, 2.0 * j as f32, (i + j) as f32, -(i as f32)]
}

fn texture() -> Texture {
    Texture::flat(N, N, (0..N * N).map(|k| texel(k % N, k / N)).collect())
}

/// The four quads' top-left pixels (the interpreter's layout: lane 4q + i at
/// column i & 1, row i >> 1 of quad q).
const QUADS: [(u32, u32); 4] = [(0, 0), (2, 0), (4, 2), (2, 6)];

/// The helper lanes: quad 0 lane 3, quad 1 lanes 0 and 1, quad 2 lane 2;
/// quad 3 is covered whole.
const HELPERS: u16 = (1 << 3) | (1 << 4) | (1 << 5) | (1 << 10);

/// Lane `l`'s pixel.
fn pixel(l: usize) -> (u32, u32) {
    let (x, y) = QUADS[l / 4];
    (x + (l & 1) as u32, y + ((l >> 1) & 1) as u32)
}

/// What FUNC of the texel gives at every pixel: d/dx = the next column's
/// texel less this one's, d/dy the next row's (an FBO: no Y flip).
fn expected(func: Func) -> [f32; 4] {
    let dx: [f32; 4] = core::array::from_fn(|c| texel(1, 0)[c] - texel(0, 0)[c]);
    let dy: [f32; 4] = core::array::from_fn(|c| texel(0, 1)[c] - texel(0, 0)[c]);
    match func {
        Func::Dfdx => dx,
        Func::Dfdy => dy,
        Func::Fwidth => core::array::from_fn(|c| dx[c].abs() + dy[c].abs()),
    }
}

/// The fragment program run on the interpreter: every lane at its texel's
/// centre, u_scale 1 and u_bias 0, with the helper lanes `helpers`. With
/// `force_mask` every P1 word has bit 2 set, as before the fix. Per lane
/// its RGBA (the f16 render target), `None` where a channel is undefined.
fn run_fs(p: &V3dProgram<'_>, helpers: u16, force_mask: bool) -> Vec<Option<[f32; 4]>> {
    let uniforms: Vec<u32> =
        p.fs.code
            .uniforms
            .iter()
            .map(|u| match u.contents {
                0 | 40 => u.data,
                P1 => u.data | if force_mask { 4 } else { 0 },
                /* u_scale (data 0..3) 1, u_bias (4..7) 0 */
                1 => if u.data < 4 { 1.0f32 } else { 0.0 }.to_bits(),
                /* QUNIFORM_FB_WPOS_Y_SCALE: an FBO (no flip) */
                0x1_0000 => 1.0f32.to_bits(),
                c => panic!("fragment uniform contents {c} (data {}) not modelled by this test", u.data),
            })
            .collect();
    let one = [1.0f32.to_bits(); LANES];
    let z = [0u32; LANES];
    let coord = |l: usize, c: usize| {
        let (x, y) = pixel(l);
        ((if c == 0 { x } else { y }) as f32 + 0.5) / N as f32
    };
    let varyings =
        (0..2).map(|c| sim::Varying { vary: core::array::from_fn(|l| coord(l, c).to_bits()), c: z }).collect();
    let inputs = FsInputs { w: one, w_centroid: one, z, x: z, y: z, back_facing: [false; LANES], varyings };
    let env = Env { textures: vec![texture()], threads: p.fs.threads, quads: true, helpers, ..Env::default() };
    let o = sim::run(p.fs.code.words, &uniforms, &Inputs::Fragment(Box::new(inputs)), &env)
        .unwrap_or_else(|e| panic!("the fragment program runs: {e}"));
    assert_eq!(o.tmu_lookups, 1, "one look-up");
    (0..LANES)
        .map(|l| {
            let h = |x: u32| sim::half_to_f32(x as u16);
            let w0 = o.tlb[0].value[l]?;
            let w1 = o.tlb[1].value[l]?;
            Some([h(w0 & 0xffff), h(w0 >> 16), h(w1 & 0xffff), h(w1 >> 16)])
        })
        .collect()
}

#[test]
fn derivatives_of_a_lookup_are_right_in_quads_with_helper_lanes() {
    /* mediump (the 16-bit TMU output) and highp on a 32-bit texture */
    for (prec, key) in [("mediump", LodKey::NONE), ("highp", RET32)] {
        for func in [Func::Dfdx, Func::Dfdy, Func::Fwidth] {
            let want = expected(func);
            with_program(VS, &fragment(func, prec), key, |p| {
                let got = run_fs(p, HELPERS, false);
                for (l, g) in got.iter().enumerate() {
                    if HELPERS & (1 << l) != 0 {
                        continue;
                    }
                    assert_eq!(*g, Some(want), "{func:?} {prec}: covered lane {l} at {:?}", pixel(l));
                }
                /* the same with every lane covered */
                for (l, g) in run_fs(p, 0, false).iter().enumerate() {
                    assert_eq!(*g, Some(want), "{func:?} {prec}: lane {l}, no helper lanes");
                }
            });
        }
    }
}

#[test]
fn the_per_pixel_mask_on_a_derivative_lookup_leaves_covered_lanes_undefined() {
    with_program(VS, &fragment(Func::Dfdx, "mediump"), LodKey::NONE, |p| {
        let got = run_fs(p, HELPERS, true);
        /* quad 0 (lane 3 a helper): lane 2's dFdx reads lane 3 */
        assert_eq!(got[2], None, "lane 2 reads its helper neighbour's missing texel");
        /* quad 3 is covered whole: still right */
        for (l, g) in got.iter().enumerate().skip(12) {
            assert_eq!(*g, Some(expected(Func::Dfdx)), "lane {l} of the covered quad");
        }
        /* with no helper lane the mask changes nothing */
        for (l, g) in run_fs(p, 0, true).iter().enumerate() {
            assert_eq!(*g, Some(expected(Func::Dfdx)), "lane {l}, no helper lanes");
        }
    });
}
