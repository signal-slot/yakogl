// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-st,shaderc-online
//!
//! On the GC7000 a uniform-block member is read with `load` from memory
//! (docs/notes/gc-ubo-const-limit.md §9). Each read of a member was its own
//! `mov` of the offset and `load`, so a shader that reads several members
//! of one 16-byte chunk, or one member twice, loaded the same place again
//! and again: a fragment shader did it for every fragment. Mesa's etnaviv
//! keeps one `load_ubo` of a place (`nir_opt_cse`). The selector now keeps
//! one `load` of a place too (select.rs `chunk_load`), and a `load` first
//! made in an arm of an `if` or in a loop body is not used again after that
//! region, where a path that skipped it would read a register nothing wrote
//! (`Sel::region`).
//!
//! The first shader is ours, written for this test in the shape of a map
//! renderer's line fragment shader (MapLibre GL's line shader, BSD-3, with
//! its paint properties in one std140 block, plus a dash texture, a trim
//! range in a branch and an alpha discard). The pins:
//!
//! - 7 `load`s, one for each chunk of the block it reads, each at its own
//!   offset; 65 instructions on the i.MX8MP's profile. It was 17 `load`s of
//!   those 7 chunks and 85 instructions. The same shader with the members as
//!   plain uniforms (in the constant file) is 53.
//! - 73 instructions on the STM32MP257F's profile (`vivante-st`), with the
//!   same 7 `load`s. The 8 more are its `fs_mul_zw_split`, which it keeps
//!   for speed (docs/notes/stm32mp257f-dk-lane-z.md 6.14): a fragment `mul`
//!   or `mad` writes no lane z or w, so one that would writes lanes x and y
//!   and a `mov` carries the result over. Two `mad`s of a lane z become a
//!   `mad` and a `mov` each (+2); the `mix`'s `mad` of four lanes and the
//!   `mul` of the colour by `alpha * u_opacity` become two `mad`s or `mul`s
//!   and a `mov` (+2 each), as does the `mul` of `rgb` (+2). Its float
//!   literals are in the constant file, which adds no instruction here.
//! - The block shader and the plain one give the same colour and the same
//!   discard on the same inputs, run in `tests/common`'s interpreter of
//!   encoded GC7000 instructions.
//!
//! The second shader reads members first inside an `if` arm, a nested arm
//! and a loop body with a trip count from the block, and again after each.
//! It must give the plain shader's result on every path: with the shared
//! `load` kept past the region, the paths that skip it read a stale
//! register (all temporaries start as a sentinel here).
//!
//! The host does not run silicon: how much a `load` per fragment costs on
//! the GC7000UL is a board measurement.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_ubo_load_share
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test gc_ubo_load_share
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

mod common;

use common::{run_mem, Rng, Run};
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::vivante::{decode, isa::Instr, listing};
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    ShcShader, SHC_STAGE_FRAGMENT, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_UBO_ADDR, SHC_VIV_CONST_UNIFORM,
    SHC_VIV_CONST_UNUSED,
};

/// The members of the line shader's block, in std140 order; the plain
/// shader declares the same names as default uniforms.
const LINE_MEMBERS: &str = "    highp vec4 u_color;
    highp vec4 u_trim_color;
    highp vec4 u_dash_params;
    highp vec2 u_trim_offset;
    highp vec2 u_trim_fade_range;
    highp float u_opacity;
    highp float u_blur;
    highp float u_width;
    highp float u_gapwidth;
    highp float u_offset;
    highp float u_emissive_strength;
    highp float u_floor_width;
    highp float u_device_pixel_ratio;
    highp float u_alpha_discard_threshold;
";

/// Each member's std140 byte in the block and its dwords.
const LINE_LAYOUT: [(&str, u32, usize); 14] = [
    ("u_color", 0, 4),
    ("u_trim_color", 16, 4),
    ("u_dash_params", 32, 4),
    ("u_trim_offset", 48, 2),
    ("u_trim_fade_range", 56, 2),
    ("u_opacity", 64, 1),
    ("u_blur", 68, 1),
    ("u_width", 72, 1),
    ("u_gapwidth", 76, 1),
    ("u_offset", 80, 1),
    ("u_emissive_strength", 84, 1),
    ("u_floor_width", 88, 1),
    ("u_device_pixel_ratio", 92, 1),
    ("u_alpha_discard_threshold", 96, 1),
];

const LINE_BODY: &str = "uniform sampler2D u_dash_image;
in vec2 v_normal;
in vec2 v_width2;
in float v_gamma_scale;
in highp vec4 v_uv;
in vec2 v_tex;
out vec4 fragColor;
void main() {
    float dist = length(v_normal) * v_width2.s;
    float blur2 = (u_blur + 1.0 / u_device_pixel_ratio) * v_gamma_scale;
    float alpha = clamp(min(dist - (v_width2.t - blur2), v_width2.s - dist) / blur2, 0.0, 1.0);
    vec4 out_color = u_color;
    float sdfdist = texture(u_dash_image, v_tex).a;
    float sdfgamma = 1.0 / (2.0 * u_device_pixel_ratio) / u_dash_params.z;
    alpha *= smoothstep(0.5 - sdfgamma / u_floor_width, 0.5 + sdfgamma / u_floor_width, sdfdist);
    highp float progress = v_uv.x;
    if (u_trim_offset.y > u_trim_offset.x) {
        highp float s = u_trim_offset.x - u_trim_fade_range.x;
        highp float e = u_trim_offset.y + u_trim_fade_range.y;
        if (progress >= s && progress <= e) {
            out_color = mix(out_color, u_trim_color, 0.5);
        }
    }
    out_color.rgb *= 1.0 + u_emissive_strength;
    out_color *= alpha * u_opacity;
    if (out_color.a < u_alpha_discard_threshold) discard;
    fragColor = out_color;
}
";

const REGION_MEMBERS: &str = "    highp vec4 a;
    highp vec4 b;
    highp vec4 c;
    highp float n;
";

const REGION_LAYOUT: [(&str, u32, usize); 4] = [("a", 0, 4), ("b", 16, 4), ("c", 32, 4), ("n", 48, 1)];

/// `b` and `c` are read first in an arm and a nested arm (so the `if` is a
/// branch, not a select), `a` first in a loop body that may not run; each
/// is read again after its region.
const REGION_BODY: &str = "in vec4 v_in;
out vec4 o;
void main() {
    vec4 r = v_in;
    if (v_in.x > 0.0) {
        r += b;
        if (v_in.y > 0.0) {
            r *= c;
        }
    }
    r += b * c;
    for (int i = 0; i < int(n); i++) {
        r += a;
    }
    o = r - a;
}
";

/// The shader with the members in one std140 block, or as default uniforms.
fn shader(members: &str, body: &str, block: bool) -> String {
    let head = if block {
        format!("layout(std140) uniform Props {{\n{members}}};\n")
    } else {
        members.lines().map(|l| format!("uniform {};\n", l.trim().trim_end_matches(';'))).collect()
    };
    format!("#version 300 es\nprecision highp float;\n{head}{body}")
}

/// What a test needs of a compiled fragment shader, copied out of the
/// compile's keep.
struct Compiled {
    code: Vec<Instr>,
    contents: Vec<u8>,
    data: Vec<u32>,
    /// Each varying's register and first lane: a varying may share its
    /// register (docs/notes/gc-varying-packing.md).
    inputs: BTreeMap<String, (u8, u8)>,
    /// Default uniform rows: name to dword offset in the stage array.
    rows: BTreeMap<String, u16>,
    color_out: u8,
}

fn text_of(name: &[c_char]) -> String {
    name.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(src: &str) -> Compiled {
    let text = CString::new(src).unwrap();
    let mut sh = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    // SAFETY: the online back end's entry; valid source, output and log.
    let rc =
        unsafe { SHC_ONLINE.compile.unwrap()(SHC_STAGE_FRAGMENT, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
    // SAFETY: the log is NUL-terminated by the entry.
    assert_eq!(rc, 0, "{:?}", unsafe { CStr::from_ptr(log.as_ptr()) });
    // SAFETY: the record's rows live as long as the compile's keep.
    let uniforms = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
    Compiled {
        code: sh
            .usc_words()
            .chunks(4)
            .map(|c| decode::decode_instr(&c.try_into().expect("four dwords")).expect("decodes"))
            .collect(),
        contents: sh.viv.const_contents().to_vec(),
        data: sh.viv.const_data().to_vec(),
        inputs: (0..sh.viv.inputs().len())
            .map(|k| {
                let io = &sh.viv.inputs()[k];
                (text_of(io.name()), (io.reg, yakogl::shaderc::viv_lane(sh.viv.inputs(), k)))
            })
            .collect(),
        rows: uniforms.iter().map(|u| (text_of(&u.name), u.dword_off)).collect(),
        color_out: sh.viv.ps_color_out_reg,
    }
}

/// Where the block's range sits in the interpreter's memory.
const BLOCK_BASE: u32 = 0x0010_0000;

/// A temporary's value before the program writes it.
const SENTINEL: u32 = 0x7f7f_0001;

/// Run `sh` on `inputs` (name, lanes) and the members' values (name,
/// lanes), from the block's range or from the constant file: the colour
/// and whether the fragment was discarded.
fn run(
    sh: &Compiled,
    layout: &[(&str, u32, usize)],
    values: &BTreeMap<&str, Vec<f32>>,
    inputs: &[(&str, Vec<f32>)],
) -> ([u32; 4], bool) {
    let mut block = vec![0u32; 256];
    let mut array = vec![0u32; 256];
    for &(name, byte, n) in layout {
        let v = &values[name];
        assert_eq!(v.len(), n);
        for (l, x) in v.iter().enumerate() {
            block[byte as usize / 4 + l] = x.to_bits();
            if let Some(&d) = sh.rows.get(name) {
                array[usize::from(d) + l] = x.to_bits();
            }
        }
    }
    let mut file = vec![[0u32; 4]; sh.contents.len().div_ceil(4).max(1)];
    for (k, (c, d)) in sh.contents.iter().zip(&sh.data).enumerate() {
        file[k / 4][k % 4] = match *c {
            SHC_VIV_CONST_UNUSED => 0,
            SHC_VIV_CONST_LITERAL => *d,
            SHC_VIV_CONST_UNIFORM => array[*d as usize],
            SHC_VIV_CONST_UBO_ADDR => {
                assert_eq!(*d, 1, "one block, the stage's first");
                BLOCK_BASE
            }
            other => panic!("constant kind {other} is not modelled by this test"),
        };
    }
    let mut init = vec![[SENTINEL; 4]; 64];
    for (name, v) in inputs {
        let (r, lane) = *sh.inputs.get(*name).unwrap_or_else(|| panic!("no input {name}: {:?}", sh.inputs));
        let shared = sh.inputs.values().filter(|(g, _)| *g == r).count() > 1;
        /* a varying of its own register fills it whole, as before; one
         * that shares its register only its own lanes */
        for (l, x) in v.iter().enumerate().take(if shared { 4 - usize::from(lane) } else { 4 }) {
            init[usize::from(r)][usize::from(lane) + l] = x.to_bits();
        }
    }
    match run_mem(&sh.code, &init, &file, &[(BLOCK_BASE, &block)]) {
        Run::Done { regs, killed } => (regs[usize::from(sh.color_out)], killed),
        Run::Unsupported(why) => panic!("the interpreter cannot run it: {why}"),
    }
}

/// The byte offset of each `load`: the s20 immediate of the `mov` that
/// wrote its offset register just before.
fn load_offsets(code: &[Instr]) -> Vec<String> {
    let text: Vec<String> = code
        .iter()
        .enumerate()
        .map(|(k, ins)| {
            let mut t = String::new();
            listing::instr_text(&mut t, k, ins).expect("lists");
            t
        })
        .collect();
    let mut out = Vec::new();
    for (k, l) in text.iter().enumerate() {
        if l.contains(" load.") {
            let prev = &text[k - 1];
            assert!(prev.contains(" mov.s32 "), "a load whose offset is not the mov before it:\n{text:#?}");
            out.push(prev.rsplit(", ").next().expect("an operand").trim().to_string());
        }
    }
    out
}

fn loads(code: &[Instr]) -> usize {
    code.iter().filter(|i| i.op().mnemonic == "load").count()
}

#[test]
fn the_line_shader_loads_each_chunk_of_its_block_once() {
    let block = compile(&shader(LINE_MEMBERS, LINE_BODY, true));
    let plain = compile(&shader(LINE_MEMBERS, LINE_BODY, false));
    let offsets = load_offsets(&block.code);
    assert_eq!(loads(&block.code), 7, "one load per chunk read: {offsets:?}");
    let mut distinct = offsets.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), offsets.len(), "a chunk loaded twice: {offsets:?}");
    /* the header says what the STM32MP257F's eight more are */
    let want = if cfg!(feature = "vivante-st") { 73 } else { 65 };
    assert_eq!(block.code.len(), want, "instructions of the block shader");
    /* The plain shader is the reference, not a pin. */
    assert_eq!(loads(&plain.code), 0);
    println!("block: {} instructions; plain: {}", block.code.len(), plain.code.len());
}

#[test]
fn the_line_shader_with_its_block_draws_what_the_plain_one_draws() {
    let block = compile(&shader(LINE_MEMBERS, LINE_BODY, true));
    let plain = compile(&shader(LINE_MEMBERS, LINE_BODY, false));
    let mut rng = Rng(0x5eed_1e55);
    let (mut killed, mut kept, mut trimmed) = (0, 0, 0);
    for round in 0..64 {
        let mut values: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
        for &(name, _, n) in &LINE_LAYOUT {
            values.insert(name, (0..n).map(|_| rng.float()).collect());
        }
        /* positive where the shader divides by them */
        for name in ["u_device_pixel_ratio", "u_floor_width"] {
            values.insert(name, vec![1.0 + rng.float().abs()]);
        }
        values.get_mut("u_dash_params").unwrap()[2] = 0.5 + rng.float().abs();
        /* half the rounds with a trim range around the progress */
        let progress = rng.float();
        if round % 2 == 0 {
            values.insert("u_trim_offset", vec![progress - 0.5, progress + 0.5]);
            trimmed += 1;
        }
        values.insert("u_alpha_discard_threshold", vec![rng.float() * 0.5]);
        let inputs = [
            ("v_normal", vec![rng.float(), rng.float()]),
            ("v_width2", vec![1.0 + rng.float().abs(), rng.float()]),
            ("v_gamma_scale", vec![0.5 + rng.float().abs()]),
            ("v_uv", vec![progress, rng.float(), rng.float(), rng.float()]),
            ("v_tex", vec![rng.float(), rng.float()]),
        ];
        let want = run(&plain, &LINE_LAYOUT, &values, &inputs);
        let got = run(&block, &LINE_LAYOUT, &values, &inputs);
        assert_eq!(got.1, want.1, "round {round}: the discard");
        if want.1 {
            killed += 1;
        } else {
            kept += 1;
            assert_eq!(got.0.map(f32::from_bits), want.0.map(f32::from_bits), "round {round}: the colour");
        }
    }
    assert!(killed > 0 && kept > 0 && trimmed > 0, "both sides tried: {killed} discarded, {kept} kept");
}

#[test]
fn a_load_made_in_a_region_is_not_used_after_it() {
    let block = compile(&shader(REGION_MEMBERS, REGION_BODY, true));
    let plain = compile(&shader(REGION_MEMBERS, REGION_BODY, false));
    let values: BTreeMap<&str, Vec<f32>> =
        [("a", vec![1.0, 2.0, 3.0, 4.0]), ("b", vec![0.5, -1.5, 2.5, -3.5]), ("c", vec![2.0, 3.0, -1.0, 0.25])]
            .into_iter()
            .collect();
    for n in [0.0f32, 2.0] {
        for (x, y) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            let mut v = values.clone();
            v.insert("n", vec![n]);
            let inputs = [("v_in", vec![x, y, 0.75, -0.25])];
            let want = run(&plain, &REGION_LAYOUT, &v, &inputs);
            let got = run(&block, &REGION_LAYOUT, &v, &inputs);
            assert_eq!(got.0.map(f32::from_bits), want.0.map(f32::from_bits), "n = {n}, v_in.xy = ({x}, {y})");
        }
    }
}
