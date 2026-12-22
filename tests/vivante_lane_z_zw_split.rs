// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 4 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_FS_ZW_SPLIT`, the test knob `gc_debug_set_lane_z_literals(4)`):
//! no fragment-shader `mul` or `mad` writes lane z or w. The host studies of
//! the STM32MP257F-DK's DK-only dEQP-GLES2 Fails (plan #443) name that one
//! predicate; mode 4 computes those lanes in x and y of a spare register and
//! copies them into place (src/shaderc/online/vivante/zw_split.rs), so one
//! image can A/B it. The board session dk-arith-mode3 confirmed it on the
//! DK, and the ST row's profile now splits by default (mode 0; pinned in
//! tests/vivante_st_zw_split_default.rs); the literal arms 1-3 do not split
//! on any row.
//!
//! Pinned here:
//!
//! - under mode 4 no `mul` or `mad` of a set of fragment shaders writes z or
//!   w (a vec4 colour multiply, dEQP's TextureRenderer `texture2D(..) *
//!   u_colorScale + u_colorBias`, a shader of the
//!   fragment_ops.interaction.basic_shader kind, one with a loop), and the
//!   mode-4 program is the mode-3 program with the split applied, one
//!   temporary more: mode 4 is mode 3 and the split, nothing else;
//! - modes 1-3 keep those instructions; mode 0 is the built row's own
//!   placement word for word, split on the ST row (`fs_mul_zw_split`) and
//!   not on the i.MX8MP's; a vertex shader compiles the same under modes 3
//!   and 4;
//! - the rewritten instructions compute what the original computed: there
//!   is no interpreter of GC7000 code in the tree, so the test evaluates
//!   `mul`, `mad` and `mov` itself over generated instructions (every write
//!   mask, swizzles, a destination that is also a source, negate, absolute,
//!   saturate, an immediate) and compares the registers;
//! - branch targets and the back-edge list follow the instructions;
//! - the C setter accepts 4 (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_lane_z_zw_split
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_lane_z_zw_split
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::vivante::build::{Builder, Dst, Src, RGROUP_TEMP, RGROUP_UNIFORM_0};
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::zw_split::{split_zw_encoded, zw_written};
use yakogl::shaderc::online::vivante::{decode, encode};
use yakogl::vivante::knobs_lane_z as knob;

fn decoded(words: &[u32]) -> Vec<Instr> {
    words.chunks(4).map(|q| decode::decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// How many `mul`s and `mad`s of a program write lane z or w.
fn zw_writers(words: &[u32]) -> usize {
    decoded(words).iter().filter(|i| zw_written(i) != 0).count()
}

/// The split applied to `words` with `tmp` as the spare register: the new
/// program and how many instructions it gained.
fn split(words: &[u32], tmp: u8, back_edges: &mut [usize]) -> (Vec<u32>, usize) {
    let n = words.len() / 4;
    let mut out = words.to_vec();
    out.resize(n * 12, 0);
    let mut room = vec![0u8; 16 * (n + 2)];
    let arena = Arena::new(&mut room);
    let added = split_zw_encoded(&arena, &mut out, n, tmp, back_edges).expect("the split");
    out.truncate((n + added) * 4);
    (out, added)
}

const MODES: [i32; 5] = [
    knob::LANE_Z_LITERALS_PROFILE,
    knob::LANE_Z_LITERALS_IMMEDIATE,
    knob::LANE_Z_LITERALS_CONSTANT_FILE,
    knob::LANE_Z_LITERALS_CONSTANT_FILE_INT,
    knob::LANE_Z_FS_ZW_SPLIT,
];

/// Mode 4 is mode 3's literal placement and the split; the literal arms 1-3
/// never split, and mode 0 and any other value split as the built row does.
#[test]
fn only_mode_4_splits_and_it_keeps_mode_3s_literal_placement() {
    for m in [1, 2, 3] {
        assert!(!knob::fs_zw_split_for(m), "mode {m} leaves the mul and mad where they are");
    }
    let row = yakogl::vivante::profile::ACTIVE.fs_mul_zw_split;
    for m in [-1, 0, 5, 7] {
        assert_eq!(knob::fs_zw_split_for(m), row, "mode {m} splits as the built row does");
    }
    assert!(knob::fs_zw_split_for(knob::LANE_Z_FS_ZW_SPLIT));
    assert_eq!(knob::LANE_Z_FS_ZW_SPLIT, 4);
    assert!(!knob::f20_literals_for(knob::LANE_Z_FS_ZW_SPLIT));
    assert!(!knob::s20_literals_for(knob::LANE_Z_FS_ZW_SPLIT));
    assert_eq!(knob::f20_literals_for(5), yakogl::vivante::backend::READS_LANE_Z_LITERALS, "5 is no mode");
    assert!(knob::s20_literals_for(5));
}

/// The setter takes 4 and hands it back as the previous mode. Per thread in
/// the host build, so no other test's compile moves.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_4() {
    use knob::gc_debug_set_lane_z_literals as set;
    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(set(knob::LANE_Z_FS_ZW_SPLIT), knob::LANE_Z_LITERALS_PROFILE);
    assert_eq!(knob::mode(), 4);
    assert!(knob::fs_zw_split());
    assert!(!knob::f20_literals() && !knob::s20_literals());
    assert_eq!(set(knob::LANE_Z_LITERALS_CONSTANT_FILE_INT), knob::LANE_Z_FS_ZW_SPLIT);
    assert!(!knob::fs_zw_split());
    assert_eq!(set(knob::LANE_Z_LITERALS_PROFILE), knob::LANE_Z_LITERALS_CONSTANT_FILE_INT);
    assert_eq!(knob::fs_zw_split(), yakogl::vivante::profile::ACTIVE.fs_mul_zw_split);
}

/// A vec4 colour multiply.
const FS_COLOUR: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    void main() { gl_FragColor = v_color * u_scale; }\n";

/// dEQP's TextureRenderer program for a 2D float texture (glsTextureTestUtil).
const FS_TEXTURE: &str = "precision mediump float;\n\
    varying vec2 v_texCoord;\n\
    uniform sampler2D u_sampler;\n\
    uniform vec4 u_colorScale;\n\
    uniform vec4 u_colorBias;\n\
    void main() { gl_FragColor = texture2D(u_sampler, v_texCoord) * u_colorScale + u_colorBias; }\n";

/// Of the fragment_ops.interaction.basic_shader kind: the random shader
/// generator's arithmetic over varyings and uniforms, written to the colour.
const FS_INTERACTION: &str = "precision mediump float;\n\
    varying vec4 v_a;\n\
    varying vec4 v_b;\n\
    uniform vec4 u_c;\n\
    uniform float u_d;\n\
    void main() {\n\
    vec4 e = v_a * u_c + v_b;\n\
    float f = e.z * u_d;\n\
    vec3 g = v_b.zwx * e.wzy;\n\
    gl_FragColor = vec4(g * f, e.w * v_a.z);\n\
    }\n";

/// Branches: a loop the compiler keeps as a loop and a conditional.
const FS_LOOP: &str = "precision mediump float;\n\
    varying vec4 v_color;\n\
    uniform vec4 u_scale;\n\
    uniform int u_n;\n\
    void main() {\n\
    vec4 c = v_color;\n\
    for (int i = 0; i < 40; i++) { if (i >= u_n) break; c = c * u_scale + v_color.wzyx; }\n\
    if (c.x > 0.5) c *= u_scale.zzww;\n\
    gl_FragColor = c;\n\
    }\n";

/// A vertex shader with a vec4 multiply and a multiply-add.
const VS: &str = "attribute vec4 a_position;\n\
    attribute vec4 a_color;\n\
    uniform vec4 u_scale;\n\
    uniform vec4 u_bias;\n\
    varying vec4 v_color;\n\
    void main() { gl_Position = a_position * u_scale; v_color = a_color * u_scale + u_bias; }\n";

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

/// The only test of this file that compiles (the cache is single-threaded by
/// contract; the mode is per thread in the host build), and it never resets
/// the compiler (`forget_compiled`): no other test of the binary compiles
/// these texts, and the cache keys the mode, so each compile below is a
/// compile.
#[test]
fn under_mode_4_no_fragment_mul_or_mad_writes_z_or_w() {
    use yakogl::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};
    use yakogl::vivante::backend::READS_LANE_Z_LITERALS;

    assert_eq!(knob::mode(), knob::LANE_Z_LITERALS_PROFILE, "the knob starts at the profile's placement");
    let own = if READS_LANE_Z_LITERALS { knob::LANE_Z_LITERALS_IMMEDIATE } else { knob::LANE_Z_LITERALS_CONSTANT_FILE };

    for (name, text) in
        [("colour", FS_COLOUR), ("texture", FS_TEXTURE), ("interaction", FS_INTERACTION), ("loop", FS_LOOP)]
    {
        let by_mode: Vec<(Vec<u32>, u16)> = MODES
            .iter()
            .map(|&m| {
                knob::set_mode(m);
                compile(SHC_STAGE_FRAGMENT, text)
            })
            .collect();
        knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);

        /* modes 1-3: the instructions the predicate names are there; the
         * default is the built row's own placement word for word, split on
         * the ST row (`fs_mul_zw_split`) */
        for (m, (words, _)) in by_mode.iter().enumerate().take(4).skip(1) {
            assert!(zw_writers(words) > 0, "{name}: mode {m} has a mul or mad that writes z or w");
        }
        if yakogl::vivante::profile::ACTIVE.fs_mul_zw_split {
            let (placed, temps) = &by_mode[own as usize];
            let (want, added) = split(placed, u8::try_from(*temps).expect("a register number"), &mut []);
            assert!(added > 0, "{name}");
            assert_eq!(by_mode[0], (want, temps + 1), "{name}: the default is mode {own}'s compile, split");
        } else {
            assert_eq!(by_mode[0], by_mode[own as usize], "{name}: the default is mode {own}'s compile");
        }

        /* mode 4: none, and nothing but the split differs from mode 3 */
        let (three, temps3) = &by_mode[3];
        let (four, temps4) = &by_mode[4];
        assert_eq!(zw_writers(four), 0, "{name}: mode 4 leaves no mul or mad writing z or w");
        let tmp = u8::try_from(*temps3).expect("a register number");
        let (want, added) = split(three, tmp, &mut []);
        assert!(added > 0, "{name}");
        assert_eq!(four, &want, "{name}: mode 4 is mode 3 with the split applied");
        assert_eq!(*temps4, temps3 + 1, "{name}: one spare register");
        /* the spare register is read only by the copies that follow it */
        for i in decoded(four) {
            let reads_tmp = (0..3).filter_map(|n| i.src(n)).any(|s| s.group == RGROUP_TEMP && s.reg == tmp as u16);
            assert_eq!(reads_tmp, i.op().name == "mov" && reads_tmp, "{name}: only a mov reads the spare register");
            if let Some(d) = i.dst().filter(|d| d.reg == tmp && i.get("DST_USE") != Some(0)) {
                assert!(matches!(i.op().name, "mul" | "mad") && d.write_mask & 0xc == 0, "{name}");
            }
        }
        if name == "loop" {
            let branches = |w: &[u32]| decoded(w).iter().filter(|i| i.get("TARGET").is_some()).count();
            assert!(branches(four) > 0, "the loop shader keeps a branch");
            assert_eq!(branches(four), branches(three));
        }
    }

    /* a vertex shader is not touched: mode 4 is mode 3 there */
    knob::set_mode(knob::LANE_Z_LITERALS_CONSTANT_FILE_INT);
    let vs3 = compile(SHC_STAGE_VERTEX, VS);
    knob::set_mode(knob::LANE_Z_FS_ZW_SPLIT);
    let vs4 = compile(SHC_STAGE_VERTEX, VS);
    knob::set_mode(knob::LANE_Z_LITERALS_PROFILE);
    assert!(zw_writers(&vs3.0) > 0, "the vertex shader has a mul or mad that writes z or w");
    assert_eq!(vs3, vs4, "a vertex shader compiles the same under modes 3 and 4");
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

/// The registers `mul`, `mad` and `mov` read and write: temporaries and the
/// constant file.
#[derive(Clone, PartialEq, Debug)]
struct Machine {
    temps: [[f32; 4]; 8],
    uniforms: [[f32; 4]; 4],
}

impl Machine {
    fn read(&self, s: Src) -> [f32; 4] {
        if s.is_immediate() {
            assert_eq!((s.amode >> 1) & 3, 0, "an f20 immediate");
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
        let v: [f32; 4] = match i.op().name {
            "mul" => core::array::from_fn(|l| src(0)[l] * src(1)[l]),
            "mad" => core::array::from_fn(|l| src(0)[l] * src(1)[l] + src(2)[l]),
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

/// Generated `mul`s and `mad`s over every write mask, with swizzled, negated
/// and absolute sources, the destination among the sources, saturate and an
/// immediate: the split program leaves every register but the spare one as
/// the original leaves it, and none of its `mul`s or `mad`s writes z or w.
#[test]
fn the_split_instructions_compute_what_the_original_computed() {
    let mut rng = Rng(0x2026_1212);
    let mut start = Machine { temps: [[0.0; 4]; 8], uniforms: [[0.0; 4]; 4] };
    for v in start.temps.iter_mut().chain(start.uniforms.iter_mut()).flatten() {
        *v = (rng.below(4001) as f32 - 2000.0) / 1000.0;
    }
    let mut split_some = 0;
    for case in 0..2000 {
        let source = |rng: &mut Rng, dst: u8| -> Src {
            if rng.below(8) == 0 {
                return Src::imm_f32([0.5, 2.0, -0.75, 1.0][rng.below(4) as usize]).expect("exact");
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
        /* every mask but the empty one, each many times */
        let mask = 1 + (case % 15) as u8;
        let mad = rng.below(2) == 0;
        let mut b = Builder::new(if mad { "mad" } else { "mul" })
            .dst(Dst::reg(dst, mask))
            .src(0, source(&mut rng, dst))
            .src(1, source(&mut rng, dst))
            .flag("SAT", rng.below(4) == 0);
        if mad {
            b = b.src(2, source(&mut rng, dst));
        }
        let ins = b.build().expect("builds");
        let words = encode::encode_instr(&ins).to_vec();

        let (out, added) = split(&words, SPARE, &mut []);
        let want_lines = match (mask & 0xc, mask & 3) {
            (0, _) => 1,
            (_, 0) => 2,
            _ => 3,
        };
        assert_eq!(1 + added, want_lines, "case {case}: mask {mask:#x}");
        assert_eq!(zw_writers(&out), 0, "case {case}");
        if added == 0 {
            assert_eq!(out, words, "case {case}: an instruction that writes x and y alone is left as it is");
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

/// Branch targets and the back-edge list are instruction indices: after the
/// split each names the instruction it named before, a rewritten one by its
/// first line, the end of the program by the new end. Anything that is not
/// a `mul` or a `mad` is carried word for word.
#[test]
fn branch_targets_and_back_edges_follow_the_instructions() {
    let t = |r: u16| Src::reg(RGROUP_TEMP, r);
    let branch = |to: u32| Builder::new("branch").set("TARGET", to).build().expect("a branch");
    let mul = |mask: u8| Builder::new("mul").dst(Dst::reg(1, mask)).src(0, t(1)).src(1, t(2)).build().expect("a mul");
    let add = Builder::new("add").dst(Dst::reg(2, 0xf)).src(0, t(1)).src(2, t(2)).build().expect("an add");
    /* 0: branch 3   1: mul .xyzw   2: add   3: mul .zw   4: branch 1 (a
     * back edge)   5: mul .xy   6: branch 7 (the end) */
    let program = [branch(3), mul(0xf), add, mul(0xc), branch(1), mul(0x3), branch(7)];
    let words: Vec<u32> = program.iter().flat_map(encode::encode_instr).collect();
    let mut back_edges = [4usize];
    let (out, added) = split(&words, 5, &mut back_edges);
    /* 0: branch   1-3: the .xyzw mul   4: add   5-6: the .zw mul   7: branch
     * 8: mul .xy   9: branch */
    assert_eq!(added, 3);
    let got = decoded(&out);
    let names: Vec<&str> = got.iter().map(|i| i.op().name).collect();
    assert_eq!(names, ["branch", "mul", "mul", "mov", "add", "mul", "mov", "branch", "mul", "branch"]);
    assert_eq!(got[0].get("TARGET"), Some(5), "the .zw mul's first line");
    assert_eq!(got[7].get("TARGET"), Some(1), "the .xyzw mul's first line");
    assert_eq!(got[9].get("TARGET"), Some(10), "the end of the program");
    assert_eq!(back_edges, [7]);
    assert_eq!(out[16..20], words[8..12], "the add is carried as it was");
    assert_eq!(out[32..36], words[20..24], "the .xy mul is carried as it was");
    assert_eq!(zw_writers(&out), 0);
    /* the lines of the .xyzw mul: the spare register's x and y from the
     * sources' z and w, the original narrowed to x and y, the copy */
    let (a, b, c) = (&got[1], &got[2], &got[3]);
    assert_eq!(a.dst(), Some(Dst::reg(5, 0x3)));
    assert_eq!(a.src(0).map(|s| (s.reg, s.swizzle)), Some((1, [2, 3, 3, 3])));
    assert_eq!(a.src(1).map(|s| (s.reg, s.swizzle)), Some((2, [2, 3, 3, 3])));
    assert_eq!(b.dst(), Some(Dst::reg(1, 0x3)));
    assert_eq!((b.src(0), b.src(1)), (Some(t(1)), Some(t(2))));
    assert_eq!(c.dst(), Some(Dst::reg(1, 0xc)));
    assert_eq!(c.src(2).map(|s| (s.group, s.reg, s.swizzle)), Some((RGROUP_TEMP, 5, [0, 0, 0, 1])));

    /* a program without such an instruction is not touched */
    let plain: Vec<u32> = [branch(1), mul(0x3), add].iter().flat_map(encode::encode_instr).collect();
    let mut edges = [0usize];
    let (same, none) = split(&plain, 5, &mut edges);
    assert_eq!((same, none, edges), (plain, 0, [0]));
}
