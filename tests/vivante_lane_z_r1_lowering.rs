// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 12 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_DP_MUL_MAD`, debug name `dp-mul-mad`, the test knob
//! `gc_debug_set_lane_z_literals(12)`): mode 11 (mode 4's literal placement,
//! the fragment and the vertex `mul`/`mad` splits), and every `dp3` and
//! `dp4` of either stage computed as a `mul`/`mad` chain in lane x of the
//! splits' spare register (src/shaderc/online/vivante/dp_split.rs,
//! `lower_dp_encoded`). Plan #443's r1-h1-knob, r1-study's H1 for the DK's
//! R1 group (constant_expressions dot/length/distance of vec3 and vec4,
//! `matrix.mul.*_vec4_mat4_*` and `dynamic_highp_vec3_mat3_fragment`): a
//! dot product multiplies lanes z and w of its sources in the ALU's lanes z
//! and w whatever lanes it writes, which mode 10 (its destination moved)
//! and mode 11 (vertex `mul`/`mad` only) leave as they are.
//!
//! Pinned here:
//!
//! - mode 12 lowers the dot products on every row, and so does the ST row's
//!   default (`profile::ChipProfile::dp_mul_mad`, pinned word for word in
//!   tests/vivante_st_r1_default.rs); the literal arms 1-3 and the split
//!   modes 4, 10, 11 and 13 do not on any row; mode 12 is mode 11 for the
//!   literal placement and both splits, and writes no other state;
//! - under mode 12 no fragment and no vertex shader of the R1 shapes keeps
//!   a `dp3` or `dp4` (mode 11 keeps them), no `mul`/`mad` of the lowering
//!   writes a lane but x, and the program is the mode-11 program with the
//!   lowering applied in the first register above the allocator's count;
//! - mode 0 keeps its dot products on the i.MX8MP's row, where it is the
//!   row's own compile, and keeps none on the ST row, where the fragment
//!   program is the row's own compile split and lowered; a shader without a
//!   `dp3`/`dp4` compiles under mode 12 as under mode 11;
//! - the lowered instructions compute what the dot product computed
//!   (generated `dp3`/`dp4` over every write mask, swizzles, negate,
//!   absolute, saturate, an immediate, a destination that is also a
//!   source), and a `dp2` is carried as it was;
//! - branch targets and the back-edge list follow the instructions;
//! - the C setter accepts 12 (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test vivante_lane_z_r1_lowering
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test vivante_lane_z_r1_lowering
//!
//! gate: test host-test,vivante-st,shaderc-online,test-knobs every-declared
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::build::{Builder, Dst, Src, RGROUP_TEMP, RGROUP_UNIFORM_0};
use yakogl::shaderc::online::vivante::dp_split::{dp_lanes_lowered, lower_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::zw_split::split_zw_encoded;
use yakogl::shaderc::online::vivante::{decode, encode};
use yakogl::vivante::knobs_lane_z as knob;

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many `dp3`s and `dp4`s a program has.
fn wide_dots(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| matches!(i.op().name, "dp3" | "dp4")).count()
}

/// Mode 12's lowering applied to `words` with `tmp` as the spare register:
/// the new program and how many instructions it gained.
fn lower(words: &[u32], tmp: u8, back_edges: &mut [usize]) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 4 * DP_MUL_MAD_LINES, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = lower_dp_encoded(&arena, &mut out, n, tmp, back_edges).expect("the lowering");
    out.truncate((n + added) * 4);
    (out, added)
}

/// Mode 4's `mul`/`mad` split applied to `words` (the ST row's default
/// fragment compile).
fn split_mul(words: &[u32], tmp: u8) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = split_zw_encoded(&arena, &mut out, n, tmp, &mut []).expect("the split");
    out.truncate((n + added) * 4);
    (out, added)
}

/// Mode 12 lowers the dot products on every row, the modes that compile as
/// mode 0 as the built row does; it is mode 11 otherwise.
#[test]
fn only_mode_12_lowers_dot_products_and_it_is_mode_11_otherwise() {
    assert_eq!(knob::LANE_Z_DP_MUL_MAD, 12);
    let row = yakogl::vivante::profile::ACTIVE.dp_mul_mad;
    for m in [1, 2, 3, 4, 10, 11, 13] {
        assert!(!knob::dp_mul_mad_for(m), "mode {m} leaves the dot products where they are");
    }
    for m in [-1, 0, 5, 6, 7, 8, 9, 14, i32::MAX] {
        assert_eq!(knob::dp_mul_mad_for(m), row, "mode {m} lowers the dot products as the built row does");
    }
    let (m11, m12) = (knob::LANE_Z_VS_ZW_SPLIT, knob::LANE_Z_DP_MUL_MAD);
    assert!(knob::dp_mul_mad_for(m12));
    assert!(knob::fs_zw_split_for(m12) && knob::vs_zw_split_for(m12), "both splits, as mode 11");
    assert!(!knob::fs_dp_split_for(m12), "not mode 10's destination move");
    assert_eq!(knob::literal_mode_for(m12), knob::literal_mode_for(m11));
    assert_eq!(knob::literal_mode_for(m12), knob::LANE_Z_FS_ZW_SPLIT);
    for p in yakogl::vivante::profile::PROFILES {
        assert!(!knob::dual16_sh_config_for(p, m12) && !knob::flop_reset_for(p, m12));
        assert_eq!(knob::st_init_word_for(p, m12), None);
    }
    assert!(!knob::ps_msaa_config_init_for(m12));
    /* what selection and codegen are handed under mode 12 */
    knob::set_mode(m12);
    let twelve = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    let lowers = knob::dp_mul_mad();
    knob::set_mode(m11);
    let eleven = (knob::f20_literals(), knob::s20_literals(), knob::fs_zw_split(), knob::vs_zw_split());
    assert!(!knob::dp_mul_mad());
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    assert!(lowers);
    assert_eq!(knob::dp_mul_mad(), row, "mode 0 lowers on the ST row only");
    assert_eq!(twelve, eleven, "mode 12 is mode 11 for selection and the splits");
}

/// The setter takes 12 and hands it back as the previous mode.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_12() {
    use knob::gc_debug_set_lane_z_literals as set;
    let row = yakogl::vivante::profile::ACTIVE.dp_mul_mad;
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::dp_mul_mad(), row);
    assert_eq!(set(knob::LANE_Z_DP_MUL_MAD), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::mode(), 12);
    assert!(knob::dp_mul_mad() && knob::fs_zw_split() && knob::vs_zw_split());
    assert_eq!(set(knob::LANE_Z_VS_ZW_SPLIT), knob::LANE_Z_DP_MUL_MAD);
    assert!(!knob::dp_mul_mad());
    assert_eq!(set(knob::LANE_Z_LITERALS_PROFILE), knob::LANE_Z_VS_ZW_SPLIT);
    assert_eq!(knob::dp_mul_mad(), row);
}

/// dEQP-GLES2 constant_expressions.builtin_functions.geometric
/// dot_vec3_fragment, as the case passes it.
const FS_CONST_DOT3: &str = "#version 100\n\
    precision highp float;\n\
    precision highp int;\n\
    bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }\n\
    uniform float ref_out0;\n\
    float out0;\n\
    void main()\n\
    {\n\
    const float cval = dot(vec3(1.0), vec3(1.0));\n\
    out0 = cval;\n\
    bool RES = isOk(out0, ref_out0, 0.05);\n\
    gl_FragColor = vec4(RES, RES, RES, 1.0);\n\
    }\n";

/// The same group's length_vec4_fragment.
const FS_CONST_LENGTH4: &str = "#version 100\n\
    precision highp float;\n\
    precision highp int;\n\
    bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }\n\
    uniform float ref_out0;\n\
    float out0;\n\
    void main()\n\
    {\n\
    const float cval = length(vec4(1.0));\n\
    out0 = cval;\n\
    bool RES = isOk(out0, ref_out0, 0.05);\n\
    gl_FragColor = vec4(RES, RES, RES, 1.0);\n\
    }\n";

/// The same group's distance_vec3_fragment.
const FS_CONST_DISTANCE3: &str = "#version 100\n\
    precision highp float;\n\
    precision highp int;\n\
    bool isOk (float a, float b, float eps) { return (abs(a-b) <= (eps*abs(b) + eps)); }\n\
    uniform float ref_out0;\n\
    float out0;\n\
    void main()\n\
    {\n\
    const float cval = distance(vec3(1.0), vec3(0.0));\n\
    out0 = cval;\n\
    bool RES = isOk(out0, ref_out0, 0.05);\n\
    gl_FragColor = vec4(RES, RES, RES, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.matrix.mul.uniform_highp_vec4_mat4_fragment.
const FS_VEC4_MAT4: &str = "varying highp vec4 v_coords;\n\
    uniform highp mat4 u_in1;\n\
    void main (void)\n\
    {\n\
    highp vec4 res = v_coords * u_in1;\n\
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.matrix.mul.dynamic_highp_vec3_mat3_fragment.
const FS_VEC3_MAT3: &str = "varying highp vec3 v_coords;\n\
    varying highp mat3 v_mat3;\n\
    void main (void)\n\
    {\n\
    highp vec3 res = v_coords * v_mat3;\n\
    gl_FragColor = vec4(res, 1.0);\n\
    }\n";

/// dEQP-GLES2 shaders.matrix.mul.dynamic_highp_vec4_mat4_vertex.
const VS_VEC4_MAT4: &str = "attribute highp vec4 a_position;\n\
    varying mediump vec4 v_color;\n\
    attribute highp vec4 a_coords;\n\
    attribute highp mat4 a_mat4;\n\
    void main (void)\n\
    {\n\
    gl_Position = a_position;\n\
    highp vec4 res = a_coords * a_mat4;\n\
    v_color = vec4(res.x, res.y, res.z+res.w, 1.0);\n\
    }\n";

/// A vertex shader whose dot products write the position itself.
const VS_POSITION: &str = "attribute vec4 a_position;\n\
    uniform mat4 u_m;\n\
    varying vec4 v_color;\n\
    void main() { gl_Position = a_position * u_m; v_color = vec4(length(a_position.xyz)); }\n";

/// No `dp3`/`dp4`: dEQP's TextureRenderer program, a pass-through vertex
/// shader and a `vec2` dot product (`dp2`).
const FS_TEXTURE: &str = "precision mediump float;\n\
    varying vec2 v_texCoord;\n\
    uniform sampler2D u_sampler;\n\
    uniform vec4 u_colorScale;\n\
    uniform vec4 u_colorBias;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord) * u_colorScale + u_colorBias; }\n";

const FS_DOT2: &str = "precision mediump float;\n\
    varying vec2 v_a;\n\
    varying vec2 v_b;\n\
    void main() { gl_FragColor = vec4(dot(v_a, v_b)); }\n";

const VS_PASS: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_coords;\n\
    varying vec4 v_coords;\n\
    void main() { gl_Position = a_position; v_coords = a_coords; }\n";

/// One compile under the knob as it stands: the program and its temporary
/// count.
fn compile(stage: u32, text: &str) -> (Vec<u32>, u16) {
    use core::ffi::c_char;
    let (mut sh, mut log) = (yakogl::shaderc::ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{text}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    (unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) }.to_vec(), sh.temps)
}

/// One compile under `mode`, the knob put back to the profile's afterwards.
fn compile_under(mode: i32, stage: u32, text: &str) -> (Vec<u32>, u16) {
    knob::set_mode(mode);
    let r = compile(stage, text);
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    r
}

/// The only test of this file that compiles (the cache is single-threaded
/// by contract; the mode is per thread in the host build, and the cache
/// keys mode 12 apart from the others).
#[test]
fn under_mode_12_no_shader_keeps_a_dp3_or_dp4() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");
    let own = if READS_LANE_Z_LITERALS { knob::LANE_Z_LITERALS_IMMEDIATE } else { knob::LANE_Z_LITERALS_CONSTANT_FILE };
    let (fs, vs) = (SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX);
    let row = yakogl::vivante::profile::ACTIVE;

    let shapes = [
        ("const dot vec3", fs, FS_CONST_DOT3),
        ("const length vec4", fs, FS_CONST_LENGTH4),
        ("const distance vec3", fs, FS_CONST_DISTANCE3),
        ("vec4*mat4 fragment", fs, FS_VEC4_MAT4),
        ("vec3*mat3 fragment", fs, FS_VEC3_MAT3),
        ("vec4*mat4 vertex", vs, VS_VEC4_MAT4),
        ("position vertex", vs, VS_POSITION),
    ];
    for (name, stage, text) in shapes {
        let (zero, temps0) = compile_under(knob::LANE_Z_LITERALS_PROFILE, stage, text);
        let (placed, temps_own) = compile_under(own, stage, text);
        let (_, temps3) = compile_under(knob::LANE_Z_LITERALS_CONSTANT_FILE_INT, stage, text);
        let (eleven, temps11) = compile_under(knob::LANE_Z_VS_ZW_SPLIT, stage, text);
        let (twelve, temps12) = compile_under(knob::LANE_Z_DP_MUL_MAD, stage, text);

        /* mode 0: the dot products stay on the i.MX8MP's row; the ST row
         * lowers them (its vertex words are pinned in
         * tests/vivante_st_r1_default.rs) */
        assert_eq!(wide_dots(&zero) > 0, !row.dp_mul_mad, "{name}: mode 0 keeps its dp3/dp4 off the ST row only");
        if stage == fs {
            if row.fs_mul_zw_split {
                let tmp = u8::try_from(temps_own).expect("a register number");
                let (split, added) = split_mul(&placed, tmp);
                let (want, lowered) = if row.dp_mul_mad { lower(&split, tmp, &mut []) } else { (split, 0) };
                assert_eq!((&zero, temps0), (&want, temps_own + u16::from(added + lowered > 0)), "{name}: mode 0");
            } else {
                assert_eq!((&zero, temps0), (&placed, temps_own), "{name}: mode 0");
            }
        } else if !row.vs_mul_zw_split {
            assert_eq!((&zero, temps0), (&placed, temps_own), "{name}: mode 0");
        }

        /* mode 11 keeps them; mode 12 none */
        let n11 = wide_dots(&eleven);
        assert!(n11 > 0, "{name}: mode 11 keeps its dp3/dp4");
        assert_eq!(wide_dots(&twelve), 0, "{name}: mode 12 leaves no dp3 or dp4");

        /* mode 12 is mode 11 with the lowering, in the first register above
         * mode 3's count (the splits' spare register, shared) */
        let tmp = u8::try_from(temps3).expect("a register number");
        let (want, added) = lower(&eleven, tmp, &mut []);
        assert!(added >= 3 * n11, "{name}: at least a mul, two mads and the copy for each");
        assert_eq!(twelve, want, "{name}: mode 12 is mode 11 with the lowering applied");
        assert_eq!(temps12, temps3 + 1, "{name}: one spare register");
        assert!(temps11 <= temps12, "{name}");

        /* only the splits' and the lowering's mul/mad lines write the spare
         * register */
        for i in decoded(&twelve) {
            let Some(d) = i.dst() else { continue };
            if d.reg == tmp && i.get("DST_USE") != Some(0) {
                assert!(matches!(i.op().name, "mul" | "mad"), "{name}: {} writes the spare register", i.op().name);
            }
        }
    }

    /* no dp3/dp4: mode 12 is mode 11 word for word */
    for (name, stage, text) in [("texture", fs, FS_TEXTURE), ("dp2", fs, FS_DOT2), ("pass", vs, VS_PASS)] {
        let eleven = compile_under(knob::LANE_Z_VS_ZW_SPLIT, stage, text);
        let twelve = compile_under(knob::LANE_Z_DP_MUL_MAD, stage, text);
        assert_eq!(wide_dots(&eleven.0), 0, "{name}");
        assert_eq!(twelve, eleven, "{name}: without a dp3/dp4 mode 12 compiles as mode 11");
    }
    let dp2 = compile_under(knob::LANE_Z_DP_MUL_MAD, fs, FS_DOT2);
    assert!(decoded(&dp2.0).iter().any(|i| i.op().name == "dp2"), "a dp2 stays a dp2");
}

/// A small generator (xorshift), so the cases are the same on every run.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }
    fn below(&mut self, n: u32) -> u32 {
        (self.next() >> 8) % n
    }
}

/// The registers `dp2`/`dp3`/`dp4`, `mul`, `mad` and `mov` read and write.
#[derive(Clone, PartialEq, Debug)]
struct Machine {
    temps: [[f32; 4]; 8],
    uniforms: [[f32; 4]; 4],
}

impl Machine {
    fn read(&self, s: Src) -> [f32; 4] {
        if s.is_immediate() {
            /* an f20 immediate: the top 20 bits of an f32, every lane */
            return [f32::from_bits(s.imm_payload_bits().expect("an immediate") << 12); 4];
        }
        let r = match s.group {
            RGROUP_TEMP => self.temps[s.reg as usize],
            RGROUP_UNIFORM_0 => self.uniforms[s.reg as usize],
            g => panic!("register group {g}"),
        };
        s.swizzle.map(|l| {
            let v = if s.abs { r[l as usize].abs() } else { r[l as usize] };
            if s.neg {
                -v
            } else {
                v
            }
        })
    }

    /// One instruction: every source is read before any lane is written.
    fn step(&mut self, i: &Instr) {
        let src = |n: usize| self.read(i.src(n).expect("the source"));
        let dot = |k: usize| -> [f32; 4] {
            let (a, b) = (src(0), src(1));
            [(0..k).map(|l| a[l] * b[l]).sum(); 4]
        };
        let v: [f32; 4] = match i.op().name {
            "dp2" => dot(2),
            "dp3" => dot(3),
            "dp4" => dot(4),
            "mul" => {
                let (a, b) = (src(0), src(1));
                core::array::from_fn(|l| a[l] * b[l])
            }
            "mad" => {
                let (a, b, c) = (src(0), src(1), src(2));
                core::array::from_fn(|l| a[l] * b[l] + c[l])
            }
            "mov" => src(2),
            other => panic!("{other} is not evaluated here"),
        };
        let sat = i.get("SAT") == Some(1);
        let d = i.dst().expect("a destination");
        for (l, v) in v.into_iter().enumerate() {
            if d.write_mask & (1 << l) != 0 {
                self.temps[d.reg as usize][l] = if sat { v.clamp(0.0, 1.0) } else { v };
            }
        }
    }

    fn run(&mut self, words: &[u32]) {
        for i in decoded(words) {
            self.step(&i);
        }
    }
}

/// The spare register of the generated cases; the instructions use 0..=6.
const SPARE: u8 = 7;

/// Generated dot products over every write mask, with swizzled, negated and
/// absolute sources, an immediate, the destination among the sources and
/// saturate: the lowered program leaves every register but the spare one
/// as the original leaves it (the values are eighths, so every product and
/// sum is exact in either order), keeps no dp3/dp4, and a dp2 is carried
/// as it was.
#[test]
fn the_lowered_dot_products_compute_what_the_original_computed() {
    let mut rng = Rng(0x2026_1223);
    let mut start = Machine { temps: [[0.0; 4]; 8], uniforms: [[0.0; 4]; 4] };
    for v in start.temps.iter_mut().chain(start.uniforms.iter_mut()).flatten() {
        *v = (rng.below(33) as f32 - 16.0) / 8.0;
    }
    let mut lowered = [0usize; 2];
    for case in 0..1500 {
        let source = |rng: &mut Rng, dst: u8| -> Src {
            if rng.below(8) == 0 {
                return Src::imm_f32((rng.below(17) as f32 - 8.0) / 4.0).expect("an f20 value");
            }
            let (group, reg) = match rng.below(4) {
                0 => (RGROUP_UNIFORM_0, rng.below(4) as u16),
                1 => (RGROUP_TEMP, dst as u16),
                _ => (RGROUP_TEMP, rng.below(7) as u16),
            };
            Src {
                group,
                reg,
                amode: 0,
                swizzle: core::array::from_fn(|_| rng.below(4) as u8),
                neg: rng.below(4) == 0,
                abs: rng.below(4) == 0,
            }
        };
        let dst = rng.below(7) as u8;
        let mask = 1 + (case % 15) as u8;
        let op = ["dp2", "dp3", "dp4"][rng.below(3) as usize];
        let ins = Builder::new(op)
            .dst(Dst::reg(dst, mask))
            .src(0, source(&mut rng, dst))
            .src(1, source(&mut rng, dst))
            .flag("SAT", rng.below(4) == 0)
            .build()
            .expect("builds");
        let words = encode::encode_instr(&ins).to_vec();

        let (out, added) = lower(&words, SPARE, &mut []);
        match op {
            "dp2" => {
                assert_eq!((&out, added), (&words, 0), "case {case}: a dp2 is carried as it was");
                assert_eq!(dp_lanes_lowered(&ins), 0);
            }
            "dp3" => {
                assert_eq!(added, 3, "case {case}: mul, two mads, the copy");
                lowered[0] += 1;
            }
            _ => {
                assert_eq!(added, 4, "case {case}: mul, three mads, the copy");
                lowered[1] += 1;
            }
        }
        assert_eq!(wide_dots(&out), 0, "case {case}");

        let (mut plain, mut rewritten) = (start.clone(), start.clone());
        plain.run(&words);
        rewritten.run(&out);
        rewritten.temps[SPARE as usize] = plain.temps[SPARE as usize];
        assert_eq!(plain, rewritten, "case {case}: {words:08x?} against {out:08x?}");
    }
    assert!(lowered[0] > 400 && lowered[1] > 400, "{lowered:?}");
}

/// Branch targets and the back-edge list follow the instructions; anything
/// that is not a dp3/dp4 is carried word for word, and the lowered lines
/// carry the dot product's own fields.
#[test]
fn branch_targets_and_back_edges_follow_the_instructions() {
    let t = |r: u16| Src::reg(RGROUP_TEMP, r);
    let branch = |to: u32| Builder::new("branch").set("TARGET", to).build().expect("a branch");
    let dp =
        |op: &str, mask: u8| Builder::new(op).dst(Dst::reg(1, mask)).src(0, t(1)).src(1, t(2)).build().expect("a dp");
    let mul = Builder::new("mul").dst(Dst::reg(2, 0xf)).src(0, t(1)).src(1, t(2)).build().expect("a mul");
    /* 0: branch 3   1: dp4 .x   2: mul .xyzw   3: dp3 .w   4: branch 1
     * (a back edge)   5: dp2 .xy   6: branch 7 (the end) */
    let program = [branch(3), dp("dp4", 0x1), mul, dp("dp3", 0x8), branch(1), dp("dp2", 0x3), branch(7)];
    let words: Vec<u32> = program.iter().flat_map(encode::encode_instr).collect();
    let mut back_edges = [4usize];
    let (out, added) = lower(&words, 5, &mut back_edges);
    /* 0: branch   1-5: the dp4   6: mul   7-10: the dp3   11: branch
     * 12: dp2   13: branch */
    assert_eq!(added, 4 + 3);
    let got = decoded(&out);
    let names: Vec<&str> = got.iter().map(|i| i.op().name).collect();
    assert_eq!(
        names,
        ["branch", "mul", "mad", "mad", "mad", "mov", "mul", "mul", "mad", "mad", "mov", "branch", "dp2", "branch"]
    );
    assert_eq!(got[0].get("TARGET"), Some(7), "the dp3's first line");
    assert_eq!(got[11].get("TARGET"), Some(1), "the dp4's first line");
    assert_eq!(got[13].get("TARGET"), Some(14), "the end of the program");
    assert_eq!(back_edges, [11]);
    assert_eq!(out[24..28], words[8..12], "the mul is carried as it was");
    assert_eq!(out[48..52], words[20..24], "the dp2 is carried as it was");
    /* the dp4's lines: w first, down to x, in the spare register's x */
    let lane = |i: &Instr, n: usize| i.src(n).map(|s| (s.reg, s.swizzle));
    for (k, l) in [3u8, 2, 1, 0].into_iter().enumerate() {
        let i = &got[1 + k];
        assert_eq!(i.dst(), Some(Dst::reg(5, 0x1)));
        assert_eq!((lane(i, 0), lane(i, 1)), (Some((1, [l; 4])), Some((2, [l; 4]))));
        if k > 0 {
            assert_eq!(lane(i, 2), Some((5, [0; 4])), "the running sum");
        }
    }
    assert_eq!(got[5].dst(), Some(Dst::reg(1, 0x1)));
    assert_eq!(got[5].src(2).map(|s| (s.group, s.reg, s.swizzle)), Some((RGROUP_TEMP, 5, [0, 0, 0, 0])));
    /* the dot product's precision bit and rounding reach every line, its
     * saturate the last one only */
    let marked = Builder::new("dp3")
        .dst(Dst::reg(1, 0x3))
        .src(0, t(1))
        .src(1, t(2))
        .flag("SAT", true)
        .set("RMODE", 1)
        .ty(2)
        .build()
        .expect("a dp3");
    let (out, _) = lower(&encode::encode_instr(&marked), 5, &mut []);
    let got = decoded(&out);
    for (k, i) in got[..3].iter().enumerate() {
        assert_eq!(i.get("RMODE"), Some(1), "line {k}");
        assert_eq!((i.get("TYPE_BIT01"), i.get("TYPE_BIT2")), (Some(2), Some(0)), "line {k}");
        assert_eq!(i.get("SAT"), Some(u32::from(k == 2)), "line {k}");
    }
    assert_eq!(got[3].get("SAT"), Some(0), "the copy is plain");

    /* a program without such an instruction is not touched */
    let plain: Vec<u32> = [branch(1), dp("dp2", 0xf), mul].iter().flat_map(encode::encode_instr).collect();
    let mut edges = [0usize];
    let (same, none) = lower(&plain, 5, &mut edges);
    assert_eq!((same, none, edges), (plain, 0, [0]));
}
