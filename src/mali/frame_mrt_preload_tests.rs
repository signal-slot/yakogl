// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame of several colour targets that starts from their old images,
//! against Mesa 26.2.1 on the drm-shim: gl_test case 106's three RGBA8
//! targets drawn twice, the second frame preloading all three
//! (tools/mali/testdata/preload_mrt3.trace: `drm_shim_ref.sh run <work>
//! tools/shaders/es300/mrt3.vert tools/shaders/es300/mrt3.frag <out> --mrt 3
//! --second-frame`), and the same with draw buffer 1 cleared alone first in
//! the second frame, glClearBufferfv(GL_COLOR, 1, {0.25, 0.5, 0.75, 1.0}),
//! so that targets 0 and 2 are preloaded and target 1 starts from its own
//! clear colour (preload_mrt3_clear1.trace, `... --second-clear-buffer 1`).
//! The `.expect.json` beside each is its preload program's region
//! (`tools/mali/pan_ref_diff.py extract <trace> fs.fragment=<va>`, the
//! "Binary" of the pre-frame draw's shader: 0x7fffffffe180 and
//! 0x7fffffffe280).
//!
//! The same:
//! - the program (`preload::colour_targets` of the mask of the preloaded
//!   targets): Mesa's words;
//! - the pre-frame DCD's flags, render target mask (0x1, Mesa's whatever
//!   the targets), blend count (the target count) and maximum Z;
//! - one blend descriptor a target: a preloaded one Mesa's byte for byte
//!   (its decoded fields packed again), one that starts cleared off
//!   (enable off, mode Off) as Mesa's is;
//! - the texture table: one texture a preloaded target, in target order,
//!   each 2D RGBA8 of the target's size, one level, one sample, swizzle
//!   RGBA, its plane at that target;
//! - the framebuffer's pre frame 0 mode: INTERSECT when every target is
//!   preloaded, ALWAYS when one is cleared (TSIX-2033,
//!   `pan_fix_frame_shader_mode`);
//! - per render target: clean tile writes (on for the cleared one only)
//!   and the clear colour (target 1's own, the preloaded ones none).
//!
//! What differs, each named: Mesa's targets are AFBC, ours linear (the
//! texture's plane is AFBC there: its type, header and sizes), and the
//! addresses are where each builder put its blocks.

use super::arena::Arena;
use super::cs::Stream;
use super::frame::*;
use super::frame_mrt_tests::{block, mesa_blend, num, take, Fields};
use super::genxml::v10::*;

const ALL: &str = include_str!("../../tools/mali/testdata/preload_mrt3.trace");
const ALL_PROGRAM: &str = include_str!("../../tools/mali/testdata/preload_mrt3.expect.json");
const APART: &str = include_str!("../../tools/mali/testdata/preload_mrt3_clear1.trace");
const APART_PROGRAM: &str = include_str!("../../tools/mali/testdata/preload_mrt3_clear1.expect.json");
const DESC: u64 = 0x7fff_fffd_0000;
/// The targets' memory: 64 rows of 256 bytes each, back to back.
const TARGET_GPU: u64 = 0x7fff_ffe0_0000;
/// Where the preload program is taken to be (Mesa's first one's address).
const BINARY: u64 = 0x7fff_ffff_e180;
/// glClearBufferfv's colour of the second trace.
const CLEAR_1: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// The words of the "words" array of a tools/mali/testdata `*.expect.json`
/// (one region).
fn expect_words(json: &str) -> Vec<u64> {
    let at = json.find("\"words\":").expect("a words array");
    let list = &json[at..];
    let list = &list[list.find('[').unwrap() + 1..list.find(']').unwrap()];
    list.split(',').map(|w| u64::from_str_radix(w.trim().trim_matches('"'), 16).unwrap()).collect()
}

/// Our preload program of the targets in `mask`: its words with the
/// padding, its preloaded registers and work register count.
fn program(mask: u8) -> (Vec<u64>, u64, u8) {
    crate::shaderc::online::store::with_scratch(|s| {
        let mut out = vec![0u64; 128];
        let p = crate::shaderc::online::mali::preload::colour_targets(&mut out, s, mask).expect("the preload compiles");
        (p.code.to_vec(), p.preload, p.work_reg_count)
    })
    .expect("the scratch arena is free")
}

fn trim(words: &[u64]) -> Vec<u64> {
    let mut w = words.to_vec();
    while w.last() == Some(&0) {
        w.pop();
    }
    w
}

/// The program of three targets, and of targets 0 and 2, are Mesa's words;
/// that of target 0 alone is the one-target preload's; every mask of the
/// back end's four targets compiles into the room the back end keeps (64
/// words, `PRELOAD_WORDS`), and an empty mask is refused.
#[test]
fn the_preload_programs_of_several_targets_are_mesa_s() {
    for (mask, json) in [(0b111u8, ALL_PROGRAM), (0b101, APART_PROGRAM)] {
        let (words, preload, wrc) = program(mask);
        let mesa = expect_words(json);
        assert_eq!(trim(&words), mesa, "mask {mask:#b}\n  ours {:016x?}\n  mesa {mesa:016x?}", trim(&words));
        assert_eq!((preload >> 48, wrc), (0x3000, 32), "mask {mask:#b}: preload r60 r61, 32 work registers");
    }
    let one = crate::shaderc::online::store::with_scratch(|s| {
        let mut out = vec![0u64; 64];
        crate::shaderc::online::mali::preload::colour(&mut out, s).expect("the preload compiles").code.to_vec()
    })
    .expect("the scratch arena is free");
    assert_eq!(program(0b1).0, one, "target 0 alone is the one-target preload");
    for mask in 1..16u8 {
        assert!(program(mask).0.len() <= 64, "mask {mask:#b}: {} words", program(mask).0.len());
    }
    let refused = crate::shaderc::online::store::with_scratch(|s| {
        let mut out = vec![0u64; 64];
        crate::shaderc::online::mali::preload::colour_targets(&mut out, s, 0).is_err()
    });
    assert_eq!(refused, Some(true), "no target to draw back");
}

fn target(i: u64) -> Target {
    Target {
        gpu: TARGET_GPU + i * 0x4000,
        width: 64,
        height: 64,
        row_stride: 256,
        format: TargetFormat::Rgba8888,
        samples: 1,
    }
}

fn context() -> Context {
    Context {
        heap: 0,
        geometry_buffer: 0,
        geometry_buffer_size: GEOMETRY_BUFFER_BYTES,
        sample_positions: 0x7fff_ffff_f000,
        tiler_max_levels: 8,
        tiler_bin_budget: (2 << 20) - 64,
        tile_budget: TileBudget::G610,
    }
}

/// A frame of three targets whose targets of `preloaded` start from their
/// old images, target 1's clear colour `clear_1` (None: the frame's),
/// ended with no draw. Returns the descriptor arena and the frame.
fn build(preloaded: u8, clear_1: Option<[f32; 4]>) -> Result<(Vec<u8>, Frame), FrameError> {
    let mut desc_m = vec![0u8; 0x4000];
    let mut words = vec![0u64; 256];
    let frame = {
        let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
        let mut cs = Stream::new(&mut words, 92);
        let mut open = begin_frame_targets(&mut desc, &mut cs, &[target(1), target(2)])?;
        open.colour_preload = Some(FrameShader { binary: BINARY, preload: 0x3000 });
        open.preload_targets = preloaded;
        open.more_clears[0] = clear_1;
        let need = open.end_desc_bytes();
        let before = desc.top();
        let frame = end_frame(&open, &mut desc, &mut cs, &context(), &target(0), [0.0, 0.0, 1.0, 1.0], None)?;
        assert!(desc.top() - before <= need, "the end took {} bytes, {need} reserved", desc.top() - before);
        frame
    };
    Ok((desc_m, frame))
}

fn at(desc: &[u8], gpu: u64, len: usize) -> &[u8] {
    let o = (gpu - DESC) as usize;
    &desc[o..o + len]
}

/// The second frame of `trace` (its targets of `preloaded` drawn back,
/// target 1 cleared to `clear_1` if any) against ours.
fn compare(trace: &str, preloaded: u8, clear_1: Option<[f32; 4]>) {
    let (desc, frame) = build(preloaded, clear_1).expect("built");
    let fbd = frame.layout.fbd.unwrap().gpu;
    let params = FramebufferParameters::unpack(at(&desc, fbd, 64).try_into().unwrap()).unwrap();
    /* the second frame's FBD: the last framebuffer the trace prints */
    let mesa_mode = trace
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("Pre Frame 0: "))
        .expect("the second frame's pre frame 0 mode");
    let want = match mesa_mode {
        "Intersect" => PrePostFrameShaderMode::INTERSECT,
        "Always" => PrePostFrameShaderMode::ALWAYS,
        m => panic!("mode {m}"),
    };
    assert_eq!(params.pre_frame_0, want, "pre frame 0");
    assert_eq!(params.pre_frame_1, PrePostFrameShaderMode::NEVER);
    assert_eq!(params.render_target_count, 3);

    /* the pre-frame DCD (DCD 0 of three) */
    let dcd = Draw::unpack(at(&desc, params.frame_shader_dcds, Draw::LENGTH).try_into().unwrap()).unwrap();
    let mut f = block(trace, "Pre frame 0", "Draw:");
    let flag = |f: &mut Fields, k: &str| take(f, k) == "true";
    assert_eq!(dcd.flags_0.allow_forward_pixel_to_kill, flag(&mut f, "Flags 0/Allow Forward Pixel To Kill"));
    assert_eq!(dcd.flags_0.allow_forward_pixel_to_be_killed, flag(&mut f, "Flags 0/Allow Forward Pixel To Be Killed"));
    assert_eq!(dcd.flags_0.clean_fragment_write, flag(&mut f, "Flags 0/Clean Fragment Write"));
    assert_eq!(dcd.flags_0.multisample_enable, flag(&mut f, "Flags 0/Multisample Enable"));
    assert_eq!(dcd.flags_0.evaluate_per_sample, flag(&mut f, "Flags 0/Evaluate per-sample"));
    assert_eq!(take(&mut f, "Flags 0/Pixel Kill Operation"), "Force Early");
    assert_eq!(take(&mut f, "Flags 0/ZS Update Operation"), "Force Early");
    assert_eq!(
        (dcd.flags_0.pixel_kill_operation, dcd.flags_0.zs_update_operation),
        (PixelKill::FORCE_EARLY, PixelKill::FORCE_EARLY)
    );
    assert_eq!(u64::from(dcd.flags_1.sample_mask), num(&mut f, "Flags 1/Sample Mask"));
    assert_eq!(u64::from(dcd.flags_1.render_target_mask), num(&mut f, "Flags 1/Render Target Mask"));
    assert_eq!(u64::from(dcd.blend_count), num(&mut f, "Blend count"));
    assert_eq!(format!("{:.6}", dcd.maximum_z), take(&mut f, "Maximum Z"));

    /* a blend descriptor a target */
    for k in 0..3u64 {
        let ours = at(&desc, dcd.blend + k * 16, 16);
        let mesa = block(trace, "Pre frame 0", &format!("Blend RT {k}:"));
        if preloaded >> k & 1 != 0 {
            let (bytes, _) = mesa_blend(mesa);
            assert_eq!(ours, bytes, "blend RT {k}");
        } else {
            let mut mesa = mesa;
            assert_eq!(take(&mut mesa, "Enable"), "false", "Mesa's RT {k} is off");
            assert_eq!(take(&mut mesa, "Internal/Mode"), "Off");
            /* `Enable` is bit 9; the internal word's mode its own */
            let internal = InternalBlend::unpack_as(
                ours[8..16].try_into().unwrap(),
                &["Fixed-Function.Conversion.Memory Format", "Fixed-Function.Conversion.Raw"],
            )
            .unwrap();
            assert!(ours[1] & 0x2 == 0 && internal.mode == BlendMode::OFF, "blend RT {k} off: {ours:02x?}");
        }
    }

    /* the textures: entry 3 of the resource table, one a preloaded target */
    let table = dcd.shader.resources & !0x3f;
    let entry = Resource::unpack(at(&desc, table + 3 * 16, 16).try_into().unwrap()).unwrap();
    assert_eq!(entry.size, field_after(trace, "Entry 3 @", "Size"), "the texture table's size");
    let read: Vec<u64> = (0..3).filter(|k| preloaded >> k & 1 != 0).collect();
    assert_eq!(entry.size, 32 * read.len() as u64);
    for (n, &k) in read.iter().enumerate() {
        let tex = Texture::unpack(at(&desc, entry.address + 32 * n as u64, 32).try_into().unwrap()).unwrap();
        let mut mesa = block(trace, &format!("Texture @{:x}", mesa_texture(trace, n)), "Texture:");
        assert_eq!(take(&mut mesa, "Format (v7)"), "RGBA8 UNORM RGBA");
        assert_eq!(tex.format, Format::RGBA8_UNORM.0 << 12 | RgbComponentOrder::RGBA.0, "texture {n}");
        assert_eq!(u64::from(tex.width), num(&mut mesa, "Width"));
        assert_eq!(u64::from(tex.height), num(&mut mesa, "Height"));
        assert_eq!(u64::from(tex.levels), num(&mut mesa, "Levels"));
        assert_eq!(u64::from(tex.sample_count), num(&mut mesa, "Sample count"));
        assert_eq!(take(&mut mesa, "Swizzle"), format!("{} (RGBA)", tex.swizzle));
        assert_eq!(tex.dimension, TextureDimension::_2D);
        let plane = GenericPlane::unpack(at(&desc, tex.surfaces, 32).try_into().unwrap()).unwrap();
        assert_eq!(plane.pointer, target(k).gpu, "texture {n} reads target {k}");
        assert_eq!((plane.row_stride, plane.width, plane.height), (256, 64, 64));
    }

    /* the render targets after the FBD's 128 bytes (no Z/S) */
    for k in 0..3u64 {
        let rt =
            RgbRenderTarget::unpack_as(at(&desc, fbd + 128 + 64 * k, 64).try_into().unwrap(), &["Writeback Format"])
                .unwrap();
        let mut mesa = block(trace, "Color Render Targets", &format!("AFBC RGB Color Render Target {k}:"));
        let (clean, mesa_clear) = mesa_rt_flags(&mut mesa);
        assert_eq!(rt.clean_tile_write_enable, clean, "RT {k}: clean tile writes");
        let clear = [rt.clear.color_0, rt.clear.color_1, rt.clear.color_2, rt.clear.color_3];
        assert_eq!(clear, mesa_clear, "RT {k}: clear colour");
    }
}

/// The first field `key` at or after the first line that starts with
/// `after`, as a number.
fn field_after(trace: &str, after: &str, key: &str) -> u64 {
    let mut lines = trace.lines().skip_while(|l| !l.trim_start().starts_with(after));
    let v = lines.find_map(|l| l.trim().strip_prefix(&format!("{key}: ")).map(str::to_string)).expect("the field");
    let mut f = Fields::new();
    f.insert(key.to_string(), v);
    num(&mut f, key)
}

/// The address of the `n`-th texture the second frame's pre-frame draw
/// names, as the trace prints it.
fn mesa_texture(trace: &str, n: usize) -> u64 {
    let from = trace.find("Pre frame 0").expect("a pre-frame draw");
    let at = trace[from..].match_indices("Texture @").nth(n).expect("the texture").0 + from + "Texture @".len();
    let hex: String = trace[at..].chars().take_while(char::is_ascii_hexdigit).collect();
    u64::from_str_radix(&hex, 16).unwrap()
}

/// A render target's clean tile writes and four clear words, from its
/// decoded fields.
fn mesa_rt_flags(f: &mut Fields) -> (bool, [u32; 4]) {
    let clean = take(f, "Clean Tile Write Enable") == "true";
    let mut c = [0u32; 4];
    for (i, w) in c.iter_mut().enumerate() {
        *w = num(f, &format!("Clear/Color {i}")) as u32;
    }
    (clean, c)
}

/// Every target preloaded: Mesa's second frame of case 106's three.
#[test]
fn three_targets_preloaded_are_mesa_s() {
    compare(last_frame(ALL), 0b111, None);
}

/// Target 1 cleared to its own colour, targets 0 and 2 preloaded.
#[test]
fn three_targets_starting_apart_are_mesa_s() {
    compare(last_frame(APART), 0b101, Some(CLEAR_1));
}

/// The trace from its second frame's pre-frame draw on (its first frame
/// has none), so that each block found is the second frame's.
fn last_frame(trace: &str) -> &str {
    let at = trace.find("Pre frame 0 @").expect("the second frame's pre-frame draw");
    &trace[at..]
}

/// What a frame of several targets that starts from their old images
/// still does not build is refused by name, and a colour preload that
/// draws back none of the frame's targets is the caller's defect.
#[test]
fn what_a_preloaded_frame_of_several_does_not_build_is_refused() {
    let mut desc_m = vec![0u8; 0x4000];
    let mut words = vec![0u64; 256];
    let mut desc = Arena::new("desc", DESC, &mut desc_m).unwrap();
    let mut cs = Stream::new(&mut words, 92);
    let shader = Some(FrameShader { binary: BINARY, preload: 0x3000 });
    /* 4x targets: the colour preload of several is the single-sampled one */
    let four = |i| Target { samples: 4, ..target(i) };
    let mut open = begin_frame_targets(&mut desc, &mut cs, &[four(1)]).unwrap();
    open.colour_preload = shader;
    let e = end_frame(&open, &mut desc, &mut cs, &context(), &four(0), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::NotBuilt(NOT_BUILT_MRT))), "{e:?}");
    /* a depth/stencil preload of a frame of several */
    let mut open = begin_frame_targets(&mut desc, &mut cs, &[target(1)]).unwrap();
    open.zs_preload =
        Some(ZsPreload { shader: FrameShader { binary: BINARY, preload: 0x3000 }, z: true, s: false, cleared: false });
    let e = end_frame(&open, &mut desc, &mut cs, &context(), &target(0), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::NotBuilt(NOT_BUILT_MRT))), "{e:?}");
    /* a preload whose mask names no target of the frame (target 2 of two) */
    let mut open = begin_frame_targets(&mut desc, &mut cs, &[target(1)]).unwrap();
    open.colour_preload = shader;
    open.preload_targets = 0b100;
    let e = end_frame(&open, &mut desc, &mut cs, &context(), &target(0), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::Invalid(INVALID_PRELOAD_TARGETS))), "{e:?}");
    /* a preloaded target whose rows the texture cannot read */
    let mut open = begin_frame_targets(&mut desc, &mut cs, &[Target { row_stride: 288, ..target(1) }]).unwrap();
    open.colour_preload = shader;
    let e = end_frame(&open, &mut desc, &mut cs, &context(), &target(0), [0.0; 4], None);
    assert!(matches!(e, Err(FrameError::NotBuilt(NOT_BUILT_PRELOAD_STRIDE))), "{e:?}");
    /* the same target cleared: nothing reads it */
    let mut open = begin_frame_targets(&mut desc, &mut cs, &[Target { row_stride: 288, ..target(1) }]).unwrap();
    open.colour_preload = shader;
    open.preload_targets = 0b01;
    end_frame(&open, &mut desc, &mut cs, &context(), &target(0), [0.0; 4], None).expect("target 1 cleared");
}
