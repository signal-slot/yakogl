// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 10 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_FS_DP_SPLIT`, debug name `fs-dp-split`, the test knob
//! `gc_debug_set_lane_z_literals(10)`): mode 4's fragment `mul`/`mad` split,
//! and no fragment-shader dot product (`dp2`, `dp3`, `dp4`) writes lane z or
//! w either (src/shaderc/online/vivante/dp_split.rs). Plan #443's
//! residual-study named the DK Fails where a dot product writes those lanes
//! (its R1: `dot`, `length`, `distance`, `normalize`, `vec4 * mat4`), which
//! the `mul`/`mad` split does not reach. The plan called it mode 7; plan
//! #548 had taken 7-9.
//!
//! Pinned here:
//!
//! - only mode 10 splits the dot products, and it has mode 4's literal
//!   placement and `mul`/`mad` split;
//! - under mode 10 no `dp2`/`dp3`/`dp4` and no `mul`/`mad` of a set of
//!   dEQP-like fragment shaders (dot of vec3 and vec4, length, distance,
//!   normalize, `vec4 * mat4`) writes z or w, and the mode-10 program is the
//!   mode-4 program with the dot-product split applied, in the same spare
//!   register;
//! - mode 0 is the built row's own compile, untouched by the dot-product
//!   split (on the ST row with its `mul`/`mad` split and its dp3/dp4
//!   lowering, `profile::ChipProfile::dp_mul_mad`); a fragment shader without a dot product and a vertex shader
//!   with one compile under mode 10 exactly as under mode 4;
//! - the rewritten instructions compute what the original computed (the
//!   test evaluates `dp2`/`dp3`/`dp4` and `mov` over generated instructions:
//!   every write mask, swizzles, a destination that is also a source,
//!   negate, absolute, saturate);
//! - branch targets and the back-edge list follow the instructions;
//! - the C setter accepts 10 (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_lane_z_dp_split
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_lane_z_dp_split
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::build::{Builder, Dst, Src, RGROUP_TEMP, RGROUP_UNIFORM_0};
use yakogl::shaderc::online::vivante::dp_split::{dp_zw_written, lower_dp_encoded, split_dp_encoded, DP_MUL_MAD_LINES};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::zw_split::{split_zw_encoded, zw_written};
use yakogl::shaderc::online::vivante::{decode, encode};
use yakogl::vivante::knobs_lane_z as knob;

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many dot products of a program write lane z or w.
fn dp_writers(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| dp_zw_written(i) != 0).count()
}

/// How many `dp3`s and `dp4`s a program has.
fn wide_dots(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| matches!(i.op().name, "dp3" | "dp4")).count()
}

/// The ST row's default dot-product lowering (`dp_split::lower_dp_encoded`)
/// applied to `words` with `tmp` as the spare register.
fn lower(words: &[u32], tmp: u8) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 4 * DP_MUL_MAD_LINES, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = lower_dp_encoded(&arena, &mut out, n, tmp, &mut []).expect("the lowering");
    out.truncate((n + added) * 4);
    (out, added)
}

/// How many `mul`s and `mad`s of a program write lane z or w.
fn mul_writers(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| zw_written(i) != 0).count()
}

/// The dot-product split applied to `words` with `tmp` as the spare
/// register: the new program and how many instructions it gained.
fn split(words: &[u32], tmp: u8, back_edges: &mut [usize]) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 8, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = split_dp_encoded(&arena, &mut out, n, tmp, back_edges).expect("the split");
    out.truncate((n + added) * 4);
    (out, added)
}

/// Mode 4's `mul`/`mad` split applied to `words` (for the built row's
/// default on the ST row).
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

/// Only mode 10 splits the dot products; it is mode 4 otherwise.
#[test]
fn only_mode_10_splits_dot_products_and_it_is_mode_4_otherwise() {
    assert_eq!(knob::LANE_Z_FS_DP_SPLIT, 10);
    for m in [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, i32::MAX] {
        assert!(!knob::fs_dp_split_for(m), "mode {m} leaves the dot products where they are");
    }
    let m = knob::LANE_Z_FS_DP_SPLIT;
    assert!(knob::fs_dp_split_for(m));
    assert!(knob::fs_zw_split_for(m), "mode 10 has mode 4's mul/mad split");
    assert_eq!(knob::f20_literals_for(m), knob::f20_literals_for(knob::LANE_Z_FS_ZW_SPLIT));
    assert_eq!(knob::s20_literals_for(m), knob::s20_literals_for(knob::LANE_Z_FS_ZW_SPLIT));
    for p in yakogl::vivante::profile::PROFILES {
        assert!(!knob::dual16_sh_config_for(p, m) && !knob::flop_reset_for(p, m));
        assert_eq!(knob::st_init_word_for(p, m), None);
    }
    assert!(!knob::ps_msaa_config_init_for(m));
}

/// The setter takes 10 and hands it back as the previous mode.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_10() {
    use knob::gc_debug_set_lane_z_literals as set;
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    assert!(!knob::fs_dp_split());
    assert_eq!(set(knob::LANE_Z_FS_DP_SPLIT), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::mode(), 10);
    assert!(knob::fs_dp_split() && knob::fs_zw_split());
    assert_eq!(set(knob::LANE_Z_FS_ZW_SPLIT), knob::LANE_Z_FS_DP_SPLIT);
    assert!(!knob::fs_dp_split());
    assert_eq!(set(knob::LANE_Z_LITERALS_PROFILE), knob::LANE_Z_FS_ZW_SPLIT);
    assert!(!knob::fs_dp_split());
}

/// dEQP's operator tests read their inputs from varyings and write the
/// result through the colour; these are of that shape.
const FS_DOT3: &str = "precision mediump float;\n\
    varying vec3 v_a;\n\
    varying vec3 v_b;\n\
    void main() { gl_FragColor = vec4(v_a.xy, dot(v_a, v_b), 1.0); }\n";

const FS_DOT4: &str = "precision highp float;\n\
    varying vec4 v_a;\n\
    uniform vec4 u_b;\n\
    void main() { gl_FragColor = vec4(v_a.x, v_a.y, dot(v_a, u_b), dot(v_a.wzyx, u_b)); }\n";

const FS_LENGTH: &str = "precision mediump float;\n\
    varying vec4 v_a;\n\
    uniform vec4 u_s;\n\
    void main() { vec2 k = v_a.xy * u_s.xy; float l = length(v_a.xyz); gl_FragColor = vec4(k, l, l * k.x + u_s.z); }\n";

const FS_DISTANCE: &str = "precision mediump float;\n\
    varying vec3 v_a;\n\
    uniform vec3 u_b;\n\
    uniform vec4 u_s;\n\
    void main() { vec2 k = v_a.xy * u_s.xy; float l = distance(v_a, u_b); gl_FragColor = vec4(k, l, l * k.y + u_s.w); }\n";

const FS_NORMALIZE: &str = "precision mediump float;\n\
    varying vec4 v_a;\n\
    void main() { gl_FragColor = vec4(normalize(v_a.xyz), dot(v_a, v_a)); }\n";

/// A row vector times a matrix: one dot product per column, the third and
/// fourth into z and w.
const FS_VEC_MAT: &str = "precision mediump float;\n\
    varying vec4 v_a;\n\
    uniform mat4 u_m;\n\
    void main() { gl_FragColor = v_a * u_m; }\n";

/// The shaders, and whether their dot product lands in lane z or w before
/// the split. This compiler keeps the dot product of `length` and
/// `distance` in x (its value feeds `sqrt`, which writes the lane), so mode
/// 10 leaves those two as mode 4 has them; the dot product a vector
/// constructor or `vec4 * mat4` writes in place is the one it moves.
const DOT_SHADERS: [(&str, &str, bool); 6] = [
    ("dot3", FS_DOT3, true),
    ("dot4", FS_DOT4, true),
    ("length", FS_LENGTH, false),
    ("distance", FS_DISTANCE, false),
    ("normalize", FS_NORMALIZE, true),
    ("vec4*mat4", FS_VEC_MAT, true),
];

/// No dot product: dEQP's TextureRenderer program and a colour multiply.
const FS_TEXTURE: &str = "precision mediump float;\n\
    varying vec2 v_texCoord;\n\
    uniform sampler2D u_sampler;\n\
    uniform vec4 u_colorScale;\n\
    uniform vec4 u_colorBias;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord) * u_colorScale + u_colorBias; }\n";

const FS_COLOUR: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    void main() { gl_FragColor = v_color * u_scale; }\n";

/// A vertex shader with dot products into z and w: not a fragment shader,
/// so mode 10 leaves it as mode 4 does.
const VS_DOT: &str = "attribute vec4 a_position;\n\
    uniform mat4 u_m;\n\
    varying vec4 v_color;\n\
    void main() { gl_Position = a_position * u_m; v_color = vec4(length(a_position)); }\n";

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
/// keys mode 10 apart from the others).
#[test]
fn under_mode_10_no_fragment_dot_product_writes_z_or_w() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");
    let own = if READS_LANE_Z_LITERALS { knob::LANE_Z_LITERALS_IMMEDIATE } else { knob::LANE_Z_LITERALS_CONSTANT_FILE };
    let fs = SHC_STAGE_FRAGMENT;

    for (name, text, in_zw) in DOT_SHADERS {
        let (zero, temps0) = compile_under(knob::LANE_Z_LITERALS_PROFILE, fs, text);
        let (placed, temps_own) = compile_under(own, fs, text);
        let (_, temps3) = compile_under(knob::LANE_Z_LITERALS_CONSTANT_FILE_INT, fs, text);
        let (four, temps4) = compile_under(knob::LANE_Z_FS_ZW_SPLIT, fs, text);
        let (ten, temps10) = compile_under(knob::LANE_Z_FS_DP_SPLIT, fs, text);

        /* mode 0: the built row's own compile, untouched by the dot-product
         * split; on the ST row split and with its dp3/dp4 lowered
         * (`profile::ChipProfile::dp_mul_mad`, tests/vivante_st_r1_default.rs) */
        let row = yakogl::vivante::profile::ACTIVE;
        if row.fs_mul_zw_split {
            let tmp = u8::try_from(temps_own).expect("a register number");
            let (split, added) = split_mul(&placed, tmp);
            let (want, lowered) = if row.dp_mul_mad { lower(&split, tmp) } else { (split, 0) };
            assert_eq!((&zero, temps0), (&want, temps_own + u16::from(added + lowered > 0)), "{name}: mode 0");
        } else {
            assert_eq!((&zero, temps0), (&placed, temps_own), "{name}: mode 0");
        }
        if row.dp_mul_mad {
            assert_eq!(wide_dots(&zero), 0, "{name}: the ST row's mode 0 keeps no dp3/dp4");
        } else {
            assert_eq!(dp_writers(&zero) > 0, in_zw, "{name}: mode 0 keeps its dot products where they were");
        }

        /* mode 4 has such a dot product; mode 10 none, and no mul or mad */
        assert_eq!(dp_writers(&four) > 0, in_zw, "{name}: mode 4, a dot product that writes z or w");
        assert_eq!(dp_writers(&ten), 0, "{name}: mode 10 leaves no dot product writing z or w");
        assert_eq!(mul_writers(&ten), 0, "{name}: mode 10 leaves no mul or mad writing z or w");

        /* mode 10 is mode 4 with the dot-product split, in mode 4's spare
         * register (the first above mode 3's count) */
        let tmp = u8::try_from(temps3).expect("a register number");
        let (want, added) = split(&four, tmp, &mut []);
        assert_eq!(added > 0, in_zw, "{name}");
        assert_eq!(ten, want, "{name}: mode 10 is mode 4 with the dot-product split applied");
        if in_zw {
            assert_eq!(temps10, temps3 + 1, "{name}: one spare register");
        } else {
            assert_eq!(temps10, temps4, "{name}: nothing split, mode 4's count");
        }
        assert!(temps4 <= temps10, "{name}");
        for i in decoded(&ten) {
            let reads_tmp = (0..3).filter_map(|n| i.src(n)).any(|s| s.group == RGROUP_TEMP && s.reg == tmp as u16);
            assert!(!reads_tmp || i.op().name == "mov", "{name}: only a mov reads the spare register");
        }
    }

    /* no dot product: mode 10 is mode 4 word for word */
    for (name, text) in [("texture", FS_TEXTURE), ("colour", FS_COLOUR)] {
        let four = compile_under(knob::LANE_Z_FS_ZW_SPLIT, fs, text);
        let ten = compile_under(knob::LANE_Z_FS_DP_SPLIT, fs, text);
        assert_eq!(dp_writers(&four.0), 0, "{name}");
        assert_eq!(ten, four, "{name}: without a dot product mode 10 compiles as mode 4");
    }

    /* a vertex shader is not touched */
    let vs4 = compile_under(knob::LANE_Z_FS_ZW_SPLIT, SHC_STAGE_VERTEX, VS_DOT);
    let vs10 = compile_under(knob::LANE_Z_FS_DP_SPLIT, SHC_STAGE_VERTEX, VS_DOT);
    assert!(dp_writers(&vs4.0) > 0, "the vertex shader has a dot product that writes z or w");
    assert_eq!(vs10, vs4, "a vertex shader compiles the same under modes 4 and 10");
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

/// The registers `dp2`/`dp3`/`dp4` and `mov` read and write.
#[derive(Clone, PartialEq, Debug)]
struct Machine {
    temps: [[f32; 4]; 8],
    uniforms: [[f32; 4]; 4],
}

impl Machine {
    fn read(&self, s: Src) -> [f32; 4] {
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
/// absolute sources, the destination among the sources and saturate: the
/// split program leaves every register but the spare one as the original
/// leaves it, and none of its dot products writes z or w.
#[test]
fn the_split_dot_products_compute_what_the_original_computed() {
    let mut rng = Rng(0x2026_1222);
    let mut start = Machine { temps: [[0.0; 4]; 8], uniforms: [[0.0; 4]; 4] };
    for v in start.temps.iter_mut().chain(start.uniforms.iter_mut()).flatten() {
        *v = (rng.below(4001) as f32 - 2000.0) / 1000.0;
    }
    let mut split_some = 0;
    for case in 0..1500 {
        let source = |rng: &mut Rng, dst: u8| -> Src {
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

        let (out, added) = split(&words, SPARE, &mut []);
        assert_eq!(added, usize::from(mask & 0xc != 0), "case {case}: mask {mask:#x}");
        assert_eq!(dp_writers(&out), 0, "case {case}");
        if added == 0 {
            assert_eq!(out, words, "case {case}: a dot product into x and y alone is left as it is");
        } else {
            split_some += 1;
        }

        let (mut plain, mut rewritten) = (start.clone(), start.clone());
        plain.run(&words);
        rewritten.run(&out);
        rewritten.temps[SPARE as usize] = plain.temps[SPARE as usize];
        assert_eq!(plain, rewritten, "case {case}: {words:08x?} against {out:08x?}");
        assert_ne!(plain, start, "case {case}: the instruction wrote something");
    }
    assert!(split_some > 1000);
}

/// Branch targets and the back-edge list follow the instructions; anything
/// that is not a dot product into z or w is carried word for word.
#[test]
fn branch_targets_and_back_edges_follow_the_instructions() {
    let t = |r: u16| Src::reg(RGROUP_TEMP, r);
    let branch = |to: u32| Builder::new("branch").set("TARGET", to).build().expect("a branch");
    let dp4 = |mask: u8| Builder::new("dp4").dst(Dst::reg(1, mask)).src(0, t(1)).src(1, t(2)).build().expect("a dp4");
    let mul = Builder::new("mul").dst(Dst::reg(2, 0xf)).src(0, t(1)).src(1, t(2)).build().expect("a mul");
    /* 0: branch 3   1: dp4 .xyzw   2: mul .xyzw   3: dp4 .w   4: branch 1
     * (a back edge)   5: dp4 .xy   6: branch 7 (the end) */
    let program = [branch(3), dp4(0xf), mul, dp4(0x8), branch(1), dp4(0x3), branch(7)];
    let words: Vec<u32> = program.iter().flat_map(encode::encode_instr).collect();
    let mut back_edges = [4usize];
    let (out, added) = split(&words, 5, &mut back_edges);
    /* 0: branch   1-2: the .xyzw dp4   3: mul   4-5: the .w dp4   6: branch
     * 7: dp4 .xy   8: branch */
    assert_eq!(added, 2);
    let got = decoded(&out);
    let names: Vec<&str> = got.iter().map(|i| i.op().name).collect();
    assert_eq!(names, ["branch", "dp4", "mov", "mul", "dp4", "mov", "branch", "dp4", "branch"]);
    assert_eq!(got[0].get("TARGET"), Some(4), "the .w dp4's first line");
    assert_eq!(got[6].get("TARGET"), Some(1), "the .xyzw dp4's first line");
    assert_eq!(got[8].get("TARGET"), Some(9), "the end of the program");
    assert_eq!(back_edges, [6]);
    assert_eq!(out[12..16], words[8..12], "the mul is carried as it was (mode 4's split is not this pass)");
    assert_eq!(out[28..32], words[20..24], "the .xy dp4 is carried as it was");
    /* the lines of the .xyzw dp4: the spare register's x, the copy */
    let (a, b) = (&got[1], &got[2]);
    assert_eq!(a.dst(), Some(Dst::reg(5, 0x1)));
    assert_eq!((a.src(0), a.src(1)), (Some(t(1)), Some(t(2))));
    assert_eq!(b.dst(), Some(Dst::reg(1, 0xf)));
    assert_eq!(b.src(2).map(|s| (s.group, s.reg, s.swizzle)), Some((RGROUP_TEMP, 5, [0, 0, 0, 0])));

    /* a program without such an instruction is not touched */
    let plain: Vec<u32> = [branch(1), dp4(0x3), mul].iter().flat_map(encode::encode_instr).collect();
    let mut edges = [0usize];
    let (same, none) = split(&plain, 5, &mut edges);
    assert_eq!((same, none, edges), (plain, 0, [0]));
}
