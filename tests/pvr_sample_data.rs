// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The data block of a PowerVR texture fetch (issue #1199): two fetches at
//! one coordinate read one block, and a fetch at an unmodified varying reads
//! the registers the iterator wrote (`powervr/prepare.rs`
//! `share_sample_data`, `read_samples_in_place`).
//!
//! An `smp` reads its coordinates, and a level, a bias or a divisor after
//! them, from consecutive temporaries. Each fetch had a run of its own,
//! filled by a move a word: in glmark2 terrain's drawn fragment program 10
//! groups did nothing else, and 3 in its vertex program.
//!
//! Lengths: a second fetch at the same coordinate costs the `smp` and its
//! `wdf`, and so does a fetch at a varying. Which block a fetch reads is
//! taken from the decoded `smp`.
//!
//! Values: every shader runs on the byte model (tests/usc_exec) and in the
//! IR interpreter at the same inputs. The model's texel is a hash of the
//! texture, the texel and the channel, so a fetch that reads another
//! fetch's words gives another colour. The selected programs of the last
//! tests are written by hand: an `if` and a loop in the forms the back end
//! has, where a shader's own may be flattened or unrolled. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_sample_data
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::ir::{AluOp, IoSlot};
use yakogl::shaderc::online::powervr::abi::vtxin_reg;
use yakogl::shaderc::online::powervr::alloc::Limits;
use yakogl::shaderc::online::powervr::chain::{build_fragment, compile_fragment, compile_vertex};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::isa_tables::ENUMS;
use yakogl::shaderc::online::powervr::listing::group_text;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};
use yakogl::shaderc::online::powervr::prepare::share_common;
use yakogl::shaderc::online::powervr::sel::{
    Bank, MachineOp, Mods, OpType, PredArm, SelDst, SelGroup, SelOp, SelSrc, SmpLod, VReg,
};
use yakogl::shaderc::online::powervr::select::Selected;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{set_compile_lod_key, LodKey};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The values a run reads: the varying or attribute `v`, the uniforms `u`
/// and `n`.
#[derive(Clone, Copy, Debug)]
struct At {
    v: [f32; 4],
    u: [f32; 4],
    n: i32,
}

/// Coordinates in different texels, both signs, and loop counts 0 to 3.
fn points() -> Vec<At> {
    (0..24)
        .map(|k| {
            let f = |a: i32, b: i32| ((k * a + b) % 47 - 23) as f32 / 16.0 + 0.01;
            At { v: [f(7, 3), f(11, 5), f(13, 1), f(5, 9)], u: [f(3, 2), f(17, 8), f(19, 4), f(23, 6)], n: k % 4 }
        })
        .collect()
}

/// A compiled program: for each `smp` the temporary its data block starts
/// at, and the number of the block it reads: an earlier `smp`'s when nothing
/// has written those registers since, a new one otherwise. And its length.
#[derive(Debug)]
struct Program {
    image: Vec<u8>,
    at: Vec<u32>,
    blocks: Vec<usize>,
    groups: usize,
}

fn program(image: Vec<u8>) -> Program {
    let temp = |o: &Operand| ENUMS.iter().find(|e| e.name == "regbank").and_then(|e| e.name_of(o.bank)) == Some("temp");
    let (mut at, mut blocks, mut fresh) = (Vec::new(), Vec::new(), 0);
    /* the blocks read so far that still hold their words */
    let mut held: Vec<(std::ops::Range<u32>, usize)> = Vec::new();
    let groups = for_each_group(&image, |off, g| {
        for d in g.dst.as_ref().map(dsts).iter().flatten().flatten().filter(|d| temp(d)) {
            held.retain(|(r, _)| !r.contains(&d.index));
        }
        if g.instrs().any(|(_, phase, r)| ops_for(r, phase).any(|o| o.name == "smp")) {
            let mut text = String::new();
            group_text(&mut text, off, g).expect("lists");
            let has = |f: &str| u32::from(text.contains(f));
            let coords = 2 + has("dmn=3d");
            let n = coords + has("proj=1") + has("pplod=1") + 2 * coords * has("lodm=gradients");
            let data = srcs(g.lower.as_ref().expect("an smp's sources"))[1].expect("its data block").index;
            let block = held.iter().find(|(r, _)| *r == (data..data + n)).map(|(_, b)| *b).unwrap_or_else(|| {
                held.push((data..data + n, fresh));
                fresh += 1;
                fresh - 1
            });
            at.push(data);
            blocks.push(block);
            let out = srcs(g.upper.as_ref().expect("an smp's sources"))[4].expect("its results").index;
            held.retain(|(r, _)| r.end <= out || out + 4 <= r.start);
        }
        Ok(())
    })
    .expect("our own bytes decode");
    Program { image, at, blocks, groups }
}

fn marker(name: &str) -> u32 {
    usc_exec::named(7, name, 99)
}

/// `src` compiled, and run at every point of `at` on the byte model and in
/// the IR interpreter: the fragment colour as RGBA8 bytes, the vertex
/// position bit for bit. `mips`: the textures may have a mipmap filter, so a
/// fetch at a varying carries its gradients; without, as terrain's
/// displacement map is drawn, its words are the coordinate alone.
fn run(stage: Stage, src: &str, mips: bool) -> Program {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Back(LodKey);
    impl Drop for Back {
        fn drop(&mut self) {
            set_compile_lod_key(self.0);
        }
    }
    let _back = Back(set_compile_lod_key(if mips { LodKey::NONE } else { LodKey { mip_free: !0, ..LodKey::NONE } }));
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, stage, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let vertex = matches!(stage, Stage::Vertex);
        let rec = if vertex {
            compile_vertex(&l.module, &l.reflection, a)
        } else {
            compile_fragment(&l.module, &l.reflection, a)
        }
        .unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let (code, rows) = unsafe {
            (
                core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize),
                core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize),
            )
        };
        let p = program(code.iter().flat_map(|w| w.to_le_bytes()).collect());
        let name_of = |n: &[core::ffi::c_char]| -> String {
            n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
        };
        let no_block = yakogl::shaderc::online::reflect::NO_BLOCK;
        let mut samplers: Vec<(u8, String)> =
            rows.iter().filter(|r| r.dword_off == no_block).map(|r| (r.binding, name_of(&r.name))).collect();
        samplers.sort();
        for pt in points() {
            let value = |name: &str, k: u32| match name {
                "u" => pt.u[k as usize].to_bits(),
                "n" => pt.n as u32,
                _ => panic!("uniform {name}"),
            };
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            inp.coeff[0] = 1.0f32.to_bits();
            for (c, x) in pt.v.iter().enumerate() {
                inp.coeff[4 + 4 * c] = x.to_bits();
                inp.vtxin[usize::from(vtxin_reg(1, 0, c as _))] = x.to_bits();
            }
            for (i, (_, name)) in samplers.iter().enumerate() {
                inp.shared[20 * i..20 * i + 4].copy_from_slice(&usc_exec::tex_state(marker(name)));
            }
            for r in rows.iter().filter(|r| r.dword_off != no_block) {
                for k in 0..r.dwords as u32 {
                    inp.shared[20 * samplers.len() + r.dword_off as usize + k as usize] = value(&name_of(&r.name), k);
                }
            }
            let ours = usc_exec::run_binary(&p.image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}\n{src}"));
            let ir_in = usc_exec::ir::IrInputs {
                input: &|_, lane| pt.v[lane as usize].to_bits(),
                uniform: &|d| {
                    let rows = l.reflection.uniforms;
                    let r = rows.iter().find(|r| (r.dword_off..r.dword_off + r.dwords).contains(&d)).expect("a row");
                    value(r.name, u32::from(d - r.dword_off))
                },
                marker: &|b| marker(&samplers.iter().find(|(x, _)| *x == b).expect("a sampler").1),
            };
            let want = usc_exec::ir::run_ir(&l.module, &ir_in).unwrap_or_else(|e| panic!("the IR: {e}\n{src}"));
            let slot = if vertex { IoSlot::Position } else { IoSlot::FragColor(0) };
            let (_, lanes) = want.outputs.iter().find(|(s, _)| *s == slot).expect("an output");
            let lanes = lanes.map(|x| f32::from_bits(x.expect("stored").0));
            if vertex {
                for (k, x) in lanes.iter().enumerate() {
                    assert_eq!(ours.get(&(k as u32)), Some(&x.to_bits()), "position {k} at {pt:?}\n{src}");
                }
            } else {
                let px = lanes.iter().rev().fold(0, |px, x| px << 8 | (x.clamp(0.0, 1.0) * 255.0).round() as u32);
                assert_eq!(ours.get(&0), Some(&px), "the pixel at {pt:?}\n{src}");
            }
        }
        p
    })
    .unwrap()
}

fn shader(body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nin vec4 v;\nuniform vec4 u;\nuniform int n;\n\
         uniform sampler2D a;\nuniform sampler2D b;\nuniform samplerCube c;\nuniform samplerCube d;\n\
         layout(location = 0) out vec4 o;\nvoid main() {{ {body} }}\n"
    )
}

/// A fragment shader's body over textures with no mipmap filter.
fn fs(body: &str) -> Program {
    run(Stage::Fragment, &shader(body), false)
}

#[test]
fn two_fetches_at_one_coordinate_read_one_block() {
    /* (the coordinate, the look-up at it) */
    for (coord, look_up) in [
        ("vec2 p = v.xy * u.xy;", "texture(a, p)"),
        ("vec2 p = v.xy * u.xy;", "textureLod(a, p, u.z)"),
        ("vec2 p = v.xy * u.xy;", "texture(a, p, 1.5)"),
        ("vec3 p = v.xyz * u.xyz;", "textureProj(a, p)"),
        ("vec3 p = v.xyz * u.xyz;", "texture(c, p)"),
        ("", "texture(a, u.xy)"),
        ("", "texture(a, v.yx)"),
        ("", "texture(a, v.xy)"),
    ] {
        for mips in [false, true] {
            /* `more` fetches: each costs its `smp` and `wdf` and one product */
            let of = |more: usize| {
                let t: String = (0..more).map(|k| format!("o *= {look_up} + u.{}; ", ["x", "y"][k])).collect();
                let t = t.replace("(a,", "(b,").replace("(c,", "(d,");
                run(Stage::Fragment, &shader(&format!("{coord} o = {look_up}; {t}")), mips)
            };
            /* the same sums and products with no second fetch */
            let none =
                run(Stage::Fragment, &shader(&format!("{coord} vec4 s = {look_up}; o = s; o *= s.wxyz + u.x; ")), mips);
            let (two, three) = (of(1), of(2));
            assert_eq!(two.blocks, [0, 0], "{look_up} mips {mips}: a block of its own");
            assert_eq!(three.blocks, [0, 0, 0], "{look_up} mips {mips}");
            assert_eq!(two.groups, none.groups + 2, "{look_up} mips {mips}: more than the smp and its wdf");
        }
    }
}

#[test]
fn a_fetch_at_a_varying_reads_the_iterated_registers() {
    for (look_up, at) in [
        ("texture(a, v.xy)", 0),
        ("texture(a, v.yz)", 1),
        ("texture(a, v.zw)", 2),
        ("textureProj(a, v.xyz)", 0),
        ("textureProj(a, v.yzw)", 1),
        ("texture(c, v.xyz)", 0),
        ("texture(c, v.yzw)", 1),
        ("textureLod(a, v.xy, v.z)", 0),
    ] {
        let p = fs(&format!("o = {look_up};"));
        /* the one iterated input, W's plane aside, starts at temporary 0 */
        assert_eq!(p.at, [at], "{look_up}");
        let computed = fs(&format!("o = {};", look_up.replace("v.", "u.")));
        let words = look_up.rsplit('.').next().unwrap().len() - 1 + 2 * usize::from(look_up.contains("Lod"));
        assert_eq!(p.groups, computed.groups - words + 8, "{look_up}: a move of its own");
    }
    /* through a variable that is not changed */
    let p = fs("vec2 p = v.xy; o = texture(a, p) * texture(b, p);");
    assert_eq!(p.at, [0, 0]);
    /* not consecutive, in another order, or computed: a block */
    for look_up in ["texture(a, v.xz)", "texture(a, v.yx)", "texture(a, v.xy + u.xy)", "texture(a, vec2(v.x, -v.y))"] {
        let p = fs(&format!("o = {look_up};"));
        assert!(p.at[0] > 3, "{look_up} reads {:?}", p.at);
    }
}

/// Words that differ, in any place, are another block.
#[test]
fn fetches_with_other_words_keep_their_blocks() {
    for body in [
        "vec2 p = v.xy * u.xy; o = vec4(texture(a, p).xy, texture(b, p.yx).zw);",
        "vec2 p = v.xy * u.xy; o = vec4(texture(a, p).xy, texture(b, vec2(p.x, v.w)).zw);",
        "vec2 p = v.xy * u.xy; o = vec4(textureLod(a, p, u.z).xy, textureLod(b, p, u.w).zw);",
        "vec2 p = v.xy * u.xy; o = vec4(texture(a, p, 1.5).xy, texture(b, p, 2.5).zw);",
        "vec3 p = v.xyz * u.xyz; o = vec4(textureProj(a, p).xy, textureProj(b, vec3(p.xy, u.w)).zw);",
        "vec2 p = v.xy * u.xy; o = vec4(texture(a, p).xy, texture(b, p, 1.5).zw);",
    ] {
        let p = fs(body);
        assert_ne!(p.blocks[0], p.blocks[1], "{body}");
    }
}

#[test]
fn a_coordinate_changed_between_two_fetches_is_read_again() {
    for body in [
        "vec2 p = v.xy * u.xy; vec4 s = texture(a, p); p.x += 0.25; vec4 t = texture(b, p); o = vec4(s.xy, t.zw);",
        "vec2 p = v.xy; vec4 s = texture(a, p); p.y = u.w; vec4 t = texture(b, p); o = vec4(s.xy, t.zw);",
        "vec2 p = v.xy; vec4 s = texture(a, p); p += s.zw; vec4 t = texture(b, p); o = vec4(s.xy, t.zw);",
        "vec2 p = v.xy; vec4 s = texture(a, p); if (v.z > 0.0) p = v.zw; vec4 t = texture(b, p); o = vec4(s.xy, t.zw);",
    ] {
        let p = fs(body);
        assert_ne!(p.blocks[0], p.blocks[1], "{body}");
    }
    /* changed and changed back: the third fetch is at the first's words */
    fs("vec2 p = v.xy * u.xy; vec2 q = p; vec4 s = texture(a, p); p = v.zw * u.zw; vec4 t = texture(b, p); p = q; \
        o = vec4(s.x, t.y, texture(b, p).zw);");
}

#[test]
fn fetches_in_the_arms_of_an_if() {
    for body in [
        /* the same coordinate in both arms, and after them */
        "vec2 p = v.xy * u.xy; vec4 s; if (v.z > 0.0) { s = texture(a, p); } else { s = texture(b, p) * 0.5; } o = s;",
        "vec2 p = v.xy * u.xy; vec4 s = vec4(0.1); if (v.z > 0.0) { s = texture(a, p); } \
         o = vec4(s.xy, texture(b, p).zw);",
        /* before them, and inside */
        "vec2 p = v.xy * u.xy; vec4 s = texture(a, p); if (v.z > 0.0) { s.xy = texture(b, p).xy; } \
         else { s.zw = texture(b, p).zw; } o = s;",
        /* a coordinate made in an arm */
        "vec4 s; if (v.z > 0.0) { vec2 q = v.xy * u.xy; s = texture(a, q); } else { vec2 q = v.yx * u.zw; \
         s = texture(a, q); } o = vec4(s.xy, texture(b, v.xy * u.xy).zw);",
        "vec4 s = vec4(0.2); if (v.z > 0.0) { s = texture(a, v.xy); if (v.w > 0.0) { s.xy = texture(b, v.xy).xy; } } \
         else if (u.x > 0.0) { s = texture(b, v.zw); } o = s;",
    ] {
        for lod in [false, true] {
            /* `textureLod` needs no derivative, so its arm may stay one */
            let body = if lod {
                body.replace("texture(", "textureLod(").replace(", p)", ", p, 0.0)").replace(", q)", ", q, 0.0)")
            } else {
                body.to_string()
            };
            let body = body.replace("textureLod(a, v.xy)", "textureLod(a, v.xy, 0.0)");
            let body = body.replace("textureLod(b, v.xy)", "textureLod(b, v.xy, 0.0)");
            let body = body.replace("textureLod(b, v.zw)", "textureLod(b, v.zw, 0.0)");
            fs(&body.replace("textureLod(b, v.xy * u.xy)", "textureLod(b, v.xy * u.xy, 0.0)"));
        }
    }
}

#[test]
fn fetches_in_a_loop() {
    for body in [
        /* one coordinate for every pass, and after the loop */
        "vec2 p = v.xy * u.xy; vec4 s = vec4(0.0); for (int i = 0; i < n; i++) { s = s.wxyz * 0.5 + \
         textureLod(a, p, 0.0) * 0.5; } o = vec4(s.xyz, textureLod(b, p, 0.0).w);",
        /* before the loop and in it, the coordinate changed by each pass */
        "vec2 p = v.xy * u.xy; vec4 s = textureLod(a, p, 0.0); for (int i = 0; i < n; i++) { \
         s.xy = textureLod(b, p, 0.0).xy; p += vec2(0.25, 0.125); } o = s;",
        /* the same, two fetches a pass, and one after the last */
        "vec2 p = v.xy; vec4 s = vec4(0.0); for (int i = 0; i < n; i++) { s.x = textureLod(a, p, 0.0).x; \
         s.y = textureLod(b, p, 0.0).y; p += vec2(0.25, 0.125); s.z = textureLod(a, p, 0.0).z; } \
         o = vec4(s.xyz, textureLod(b, p, 0.0).w);",
        "vec4 s = vec4(0.0); for (int i = 0; i < n; i++) { s.x = textureLod(a, v.xy, 0.0).x; \
         s.y = textureLod(b, v.xy, 0.0).y; } o = vec4(s.xyz, 1.0);",
    ] {
        fs(body);
    }
}

/// Terrain's vertex shader displaces by two maps at one coordinate.
#[test]
fn two_fetches_of_a_vertex_shader_read_one_block() {
    let vs = |body: &str| {
        let src = format!(
            "#version 300 es\nlayout(location = 0) in vec4 v;\nuniform vec4 u;\n\
             uniform sampler2D a;\nuniform sampler2D b;\nvoid main() {{ {body} }}\n"
        );
        run(Stage::Vertex, &src, false)
    };
    /* two runs of two registers written, as in `two` */
    let one = vs("vec4 s = texture(a, v.xy); gl_Position = vec4(s.zw, s.xy);");
    let two = vs("vec4 s = texture(a, v.xy); vec4 t = texture(b, v.xy); gl_Position = vec4(s.xy, t.zw);");
    assert_eq!(two.blocks[0], two.blocks[1]);
    assert_eq!(two.groups, one.groups + 2);
    let other = vs("vec4 s = texture(a, v.xy); vec4 t = texture(b, v.xw); gl_Position = vec4(s.xy, t.zw);");
    assert_ne!(other.blocks[0], other.blocks[1]);
}

/// A shared block that makes the program need more registers than there are
/// is given up: the program is built with a block for each fetch.
#[test]
fn a_block_that_does_not_fit_is_not_shared() {
    /* `p` is read on after the fetches, and so lives beside the block. The
     * colour is one value: with four, the registers free for its run
     * (alloc.rs, `Windows`) change the length with the limit too */
    let body = "vec2 p = v.xy * u.xy; vec4 s = texture(a, p); vec2 q = s.zw * p.yx; vec4 m = vec4(q, p) * s; \
                vec4 w = m.wzyx * u + s * p.xyxy; w = w * w.yzwx + m; \
                vec4 t = texture(b, p); o = vec4(dot(t * p.xyxy, w));";
    let build = |temps: u16| {
        let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
        store::with_scratch(|a| {
            let _keep = store::begin_keep().expect("keep");
            let text = a.alloc_str(&shader(body)).unwrap();
            let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}", e.msg));
            let limits = Limits { temps, shared: 256, vtx_in: 128, coeff: 256 };
            let mut buf = vec![0u8; 1 << 16];
            let b = build_fragment(&l.module, limits, a, &mut buf).ok()?;
            Some((b.temps, program(buf[..b.len].to_vec())))
        })
        .unwrap()
    };
    let (temps, shared) = build(252).expect("fits the file");
    assert_eq!(shared.blocks, [0, 0]);
    let (mut kept, mut given_up) = (0, 0);
    for limit in (4..=temps).rev() {
        let Some((used, p)) = build(limit) else { break };
        assert!(used <= limit);
        if p.blocks == [0, 0] {
            assert_eq!((p.groups, given_up), (shared.groups, 0), "{limit} temporaries");
            kept += 1;
        } else {
            assert_eq!((p.blocks, p.groups), (vec![0, 1], shared.groups + 2), "{limit} temporaries");
            given_up += 1;
        }
    }
    assert!(kept > 0 && given_up > 0, "{kept} limits with the block shared, {given_up} without");
}

/* Programs as selection and the chain hand them to `share_common`. */

fn virt(v: u32) -> Option<SelSrc> {
    Some(SelSrc::Virtual { v: VReg(v), mods: Mods::default() })
}

fn fixed(bank: Bank, reg: u16) -> Option<SelSrc> {
    Some(SelSrc::Fixed { bank, reg, mods: Mods::default() })
}

fn group(op: SelOp, dst: Option<u32>, srcs: [Option<SelSrc>; 3]) -> SelGroup {
    SelGroup { op, ty: OpType::F32, dst: dst.map(|d| SelDst::Virtual(VReg(d))), srcs }
}

fn marker_group(op: SelOp) -> SelGroup {
    group(op, None, [None; 3])
}

/// A fetch at (`x`, `y`) into `dst..dst + 4`, its block at `block`.
fn fetch(block: u32, [x, y]: [Option<SelSrc>; 2], dst: u32) -> Vec<SelGroup> {
    let op = SelOp::Sample {
        binding: 0,
        proj: false,
        lod: SmpLod::Implicit,
        fetch: false,
        offset: None,
        cube: false,
        layer: false,
        gather: false,
        ms: false,
    };
    vec![
        group(SelOp::Copy, Some(block), [x, None, None]),
        group(SelOp::Copy, Some(block + 1), [y, None, None]),
        group(op, Some(dst), [fixed(Bank::Shared, 0), virt(block), fixed(Bank::Shared, 8)]),
        marker_group(SelOp::WaitData),
    ]
}

/// The data block each fetch of `parts` reads after `share_common`, as the
/// first register of a run, and how many groups are left.
fn blocks_of(parts: &[Vec<SelGroup>]) -> (Vec<SelSrc>, usize) {
    let groups = parts.concat();
    let sel = Selected { groups: &groups, vregs: 64, outputs: &[], inputs: &[], discard: None, alpha_to_one: None };
    let mut buf = vec![0u8; 64 << 10];
    let arena = Arena::new(&mut buf);
    let out = share_common(&sel, &arena).expect("shares");
    let samples = out.groups.iter().filter(|g| matches!(g.op, SelOp::Sample { .. }));
    (samples.map(|g| g.srcs[1].expect("a block")).collect(), out.groups.len())
}

/// The coordinate of the hand-written programs: two uniforms.
fn uv() -> [Option<SelSrc>; 2] {
    [fixed(Bank::Shared, 40), fixed(Bank::Shared, 41)]
}

fn arm(a: PredArm) -> Vec<SelGroup> {
    vec![marker_group(SelOp::Pred(a))]
}

fn test_p0() -> Vec<SelGroup> {
    vec![group(SelOp::Machine(MachineOp::LoopTest), None, [fixed(Bank::Shared, 50), None, None])]
}

fn edge(op: SelOp) -> Vec<SelGroup> {
    vec![marker_group(op)]
}

/// `v = <shared 44 + k>`: a write of a register a coordinate is read from.
fn write(v: u32, k: u16) -> Vec<SelGroup> {
    vec![group(SelOp::Copy, Some(v), [fixed(Bank::Shared, 44 + k), None, None])]
}

#[test]
fn a_block_of_an_arm_is_read_in_that_arm_alone() {
    use PredArm::{Else, End, Then};
    let f = |block, dst| fetch(block, uv(), dst);
    /* each arm, and after both */
    let (b, _) = blocks_of(&[test_p0(), arm(Then), f(10, 20), arm(Else), f(12, 24), arm(End), f(14, 28)]);
    assert_eq!(b.iter().map(|s| Some(*s)).collect::<Vec<_>>(), [virt(10), virt(12), virt(14)]);
    /* twice in one arm; the other arm has its own */
    let (b, _) = blocks_of(&[test_p0(), arm(Then), f(10, 20), f(16, 32), arm(Else), f(12, 24), f(18, 36), arm(End)]);
    assert_eq!(b.iter().map(|s| Some(*s)).collect::<Vec<_>>(), [virt(10), virt(10), virt(12), virt(12)]);
    /* filled before the `if`: read in both arms, in an `if` inside one, and
     * after them */
    let inner = [test_p0(), arm(Then), f(16, 32), arm(Else), arm(End)].concat();
    let (b, n) =
        blocks_of(&[f(10, 20), test_p0(), arm(Then), inner, f(12, 24), arm(Else), f(14, 28), arm(End), f(18, 36)]);
    assert!(b.iter().all(|s| Some(*s) == virt(10)), "{b:?}");
    /* five fetches, one pair of moves, the tests and the edges */
    assert_eq!(n, 5 * 2 + 2 + 2 + 6);
    /* an `if` that is over, inside the same arm */
    let inner = [test_p0(), arm(Then), f(10, 20), arm(Else), arm(End)].concat();
    let (b, _) = blocks_of(&[test_p0(), arm(Then), inner, f(12, 24), arm(Else), f(14, 28), arm(End)]);
    assert_eq!(b.iter().map(|s| Some(*s)).collect::<Vec<_>>(), [virt(10), virt(12), virt(14)]);
}

#[test]
fn a_register_written_between_two_fetches_keeps_their_blocks_apart() {
    /* register 1 and 2 hold the coordinate, written twice: a local a loop
     * carries has such a home */
    let at = [virt(1), virt(2)];
    let start = [write(1, 0), write(2, 1)].concat();
    let (b, _) = blocks_of(&[start.clone(), fetch(10, at, 20), fetch(12, at, 24), write(1, 2), write(2, 3)]);
    assert_eq!(b[0], b[1], "written only after both");
    for k in [1, 2] {
        let (b, _) = blocks_of(&[start.clone(), fetch(10, at, 20), write(k, 2), fetch(12, at, 24)]);
        assert_ne!(b[0], b[1], "register {k}");
    }
    /* written in an arm that is over */
    let maybe = [test_p0(), arm(PredArm::Then), write(2, 2), arm(PredArm::Else), arm(PredArm::End)].concat();
    let (b, _) = blocks_of(&[start.clone(), fetch(10, at, 20), maybe, fetch(12, at, 24)]);
    assert_ne!(b[0], b[1]);
}

#[test]
fn a_block_from_before_a_loop_is_read_in_it_only_if_no_pass_writes_the_coordinate() {
    let at = [virt(1), virt(2)];
    let start = [write(1, 0), write(2, 1)].concat();
    let (top, back) = (edge(SelOp::LoopBegin), [test_p0(), edge(SelOp::LoopEnd)].concat());
    let (b, _) =
        blocks_of(&[start.clone(), fetch(10, at, 20), top.clone(), fetch(12, at, 24), back.clone(), fetch(14, at, 28)]);
    assert!(b.iter().all(|s| *s == b[0]), "{b:?}");
    /* the write comes after the fetch, and the next pass reads it */
    let (b, _) = blocks_of(&[
        start.clone(),
        fetch(10, at, 20),
        top.clone(),
        fetch(12, at, 24),
        fetch(16, at, 32),
        write(1, 2),
        back.clone(),
    ]);
    assert_ne!(b[0], b[1]);
    assert_eq!(b[1], b[2], "two fetches of one pass");
    /* a block filled in a loop is not read after it */
    let (b, _) = blocks_of(&[start, top, fetch(10, at, 20), back, fetch(12, at, 24)]);
    assert_ne!(b[0], b[1]);
}

/// A fixed temporary is an iterated varying, which nothing writes. Should a
/// group write one, a fetch there has its block.
#[test]
fn a_written_fixed_temporary_is_not_read_in_place() {
    let at = [fixed(Bank::Temp, 3), fixed(Bank::Temp, 4)];
    let (b, n) = blocks_of(&[fetch(10, at, 20)]);
    assert_eq!((Some(b[0]), n), (fixed(Bank::Temp, 3), 2));
    let w = SelGroup {
        dst: Some(SelDst::Fixed { bank: Bank::Temp, reg: 4 }),
        ..group(SelOp::Alu(AluOp::Fadd), None, [virt(1), virt(2), None])
    };
    let (b, _) = blocks_of(&[fetch(10, at, 20), vec![w], fetch(12, at, 24)]);
    assert_eq!(b.iter().map(|s| Some(*s)).collect::<Vec<_>>(), [virt(10), virt(12)]);
}
