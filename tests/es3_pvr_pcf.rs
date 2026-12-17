// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The compare per texel (PCF) of a shadow look-up on the PowerVR online back
//! end, for every filter a sampler has (docs/es3/pvr-2darray.md section
//! 7.2; select.rs `pcf_taps` and `shadow_compare`, src/pvr/backend.rs
//! `shadow_filter_word`): the program computes the level of detail, takes
//! the level a `*_MIPMAP_NEAREST` filter reads or the two a
//! `*_MIPMAP_LINEAR` filter blends, gathers the bilinear footprint at each
//! (pco's `tg4`), compares each tap, weights the four results by
//! `fract(coord * size - 0.5)` at that level's size (rounded to 0 or 1 for a
//! NEAREST filter within the level) and mixes the two levels by the
//! fraction of the level of detail. The filter is sampler meta dword 13, so
//! one program serves every filter and wrap mode.
//!
//! - The program's shape: the plain sample and two gathers at a replaced
//!   level, on a 2D sampler, a native 2D array (`tao`) and a stacked one,
//!   the quad's derivatives only where the level is implicit in a fragment
//!   shader.
//! - The arithmetic, on the CPU (`pcf_model`, operation for operation as
//!   the program computes it), against the shared texture reference
//!   (src/shaderc/online/texref.rs `sample_layer_compare`, dEQP's
//!   percentage-closer filter) over the six minification filters, both
//!   magnification filters and the three wrap modes: MIRRORED_REPEAT
//!   included, whose weights are those of the unwrapped coordinate because
//!   the TPU's gather wraps each tap index (pco's tg4 changes neither the
//!   coordinate nor the tap order).
//! - The compiled programs, in the byte model against `pcf_model`: the
//!   levels the gathers read and the result, for each filter word, under
//!   `textureLod`, `textureGrad`, a bias and the implicit level.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_pcf
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use std::collections::BTreeMap;
use yakogl::shaderc::online::powervr::chain::{compile_fragment, compile_vertex};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::texref::{self, Compare, CompareFunc, Filter, Level, MinFilter, Sampler, Texture, Wrap};
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{set_compile_lod_key, LodKey};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets,
/// and the switches are process-wide: one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The native-array switch set for the closure, and back at its default
/// after it, panic or not.
fn with_native_array<T>(on: bool, f: impl FnOnce() -> T) -> T {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            yakogl::shaderc::pvr_set_native_array(yakogl::shaderc::PVR_NATIVE_ARRAY_DEFAULT);
        }
    }
    let _off = Off;
    yakogl::shaderc::pvr_set_native_array(i32::from(on));
    f()
}

/* ---- the filter word ----------------------------------------------------- */

/// Sampler meta dword 13 as src/pvr/backend.rs `shadow_filter_word` writes
/// it for `sp` over `levels` levels (the back end's own unit test pins the
/// function; this is its specification, written over texref's sampler).
fn filter_word(sp: &Sampler, levels: u32) -> u32 {
    let mag_linear = sp.mag == Filter::Linear;
    let min_linear = sp.min.within_level() == Filter::Linear;
    let chain = levels > 1;
    let mip = if chain { sp.min.mipmap() } else { None };
    if !mag_linear && !min_linear && mip != Some(true) {
        return 0;
    }
    let mut m = 1;
    if !mag_linear {
        m |= 2;
    }
    if !min_linear {
        m |= 4;
    }
    match mip {
        Some(false) => m |= 8,
        Some(true) => m |= 16,
        None => {}
    }
    m | (levels - 1).min(15) << 8
}

/* ---- the program's arithmetic on the CPU ---------------------------------- */

/// The level(s) `pcf_taps` reads at level of detail `lambda` under filter
/// word `word`, and the blend weight of the second and whether the filter
/// within the level is NEAREST, each operation as the program computes it.
fn pcf_levels(word: u32, lambda: f32) -> ([f32; 2], f32, bool) {
    let bit = |b: u32| word & b != 0;
    let minified = 0.0 < lambda;
    let nearest = if minified { bit(4) } else { bit(2) };
    let top = ((word >> 8) & 15) as f32;
    let clamped = lambda.max(0.0).min(top);
    let first = clamped.floor();
    let fraction = clamped + -first;
    let second = (first + 1.0).min(top);
    /* the program's ffma(lambda, -1, -0.5), exact */
    let q = -lambda + -0.5;
    let ceil = -q.floor();
    let nearest_level = (ceil + -1.0).max(0.0).min(top);
    let blend = minified && bit(16);
    let one = if bit(8) { nearest_level } else { 0.0 };
    let pick = if bit(16) { first } else { one };
    let d1 = if minified { pick } else { 0.0 };
    let d2 = if blend { second } else { d1 };
    ([d1, d2], if blend { fraction } else { 0.0 }, nearest)
}

/// mix(a, b, t) as the program computes it: t * (b - a) + a.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    t * (b + -a) + a
}

/// One level's weighted compares: `c` the four taps' compares in gather
/// order, `(u, v)` the coordinate, `(w, h)` the level's size.
fn level_pcf(c: [f32; 4], [u, v]: [f32; 2], [w, h]: [u32; 2], nearest: bool) -> f32 {
    let weight = |x: f32, n: u32| {
        let s = x * (n as i32 as f32) + -0.5;
        let fract = s + -s.floor();
        match (nearest, 0.5 <= fract) {
            (false, _) => fract,
            (true, true) => 1.0,
            (true, false) => 0.0,
        }
    };
    let (fu, fv) = (weight(u, w), weight(v, h));
    mix(mix(c[0], c[1], fu), mix(c[2], c[3], fu), fv)
}

/// What the program's PCF arm returns: the level(s) from `lambda`, at each
/// the compares of the taps `gather(level)` returns weighted at the size
/// `size(level)`, the two mixed.
fn pcf_model(
    word: u32,
    lambda: f32,
    uv: [f32; 2],
    gather: impl Fn(u32) -> [f32; 4],
    size: impl Fn(u32) -> [u32; 2],
) -> f32 {
    let ([d1, d2], t, nearest) = pcf_levels(word, lambda);
    let at = |d: f32| level_pcf(gather(d as u32), uv, size(d as u32), nearest);
    mix(at(d1), at(d2), t)
}

/* ---- against texref ------------------------------------------------------ */

/// A deterministic depth in [0, 1) per texel.
fn depth(seed: u32, level: u32, layer: u32, i: u32, j: u32) -> f32 {
    let mut h = seed ^ 0x9e37_79b9;
    for x in [level, layer, i, j] {
        h = (h ^ x).wrapping_mul(0x0100_0193).rotate_left(13);
    }
    (h % 997) as f32 / 997.0
}

/// A 16x8 depth texture of `layers` layers and its full chain of five
/// levels, R the depth.
fn chain(layers: u32) -> Texture {
    let mut levels = Vec::new();
    let (mut w, mut h) = (16u32, 8u32);
    for l in 0..5 {
        let faces =
            (0..layers).map(|k| (0..w * h).map(|n| [depth(7, l, k, n % w, n / w), 0.0, 0.0, 1.0]).collect()).collect();
        levels.push(Level { width: w, height: h, faces });
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    Texture { cube: false, min: MinFilter::Nearest, levels }
}

/// The TPU's gather at level `d` of `t`'s layer `layer` (pco's tg4: the
/// bilinear footprint, each tap index wrapped by the sampler's mode as a
/// LINEAR filter wraps it): R of (i0, j0), (i1, j0), (i0, j1), (i1, j1),
/// i0 = floor(s * w - 0.5).
fn tpu_gather(t: &Texture, sp: &Sampler, layer: usize, d: u32, [s, tc]: [f32; 2]) -> [[f32; 4]; 4] {
    let l = &t.levels[d as usize];
    let (x0, y0) = ((s * l.width as f32 - 0.5).floor() as i32, (tc * l.height as f32 - 0.5).floor() as i32);
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
        let i = texref::wrap_index(sp.wrap_s, x0 + dx, l.width);
        let j = texref::wrap_index(sp.wrap_t, y0 + dy, l.height);
        l.faces[layer][(j * l.width + i) as usize]
    })
}

const MIN_FILTERS: [MinFilter; 6] = [
    MinFilter::Nearest,
    MinFilter::Linear,
    MinFilter::NearestMipmapNearest,
    MinFilter::LinearMipmapNearest,
    MinFilter::NearestMipmapLinear,
    MinFilter::LinearMipmapLinear,
];
const WRAPS: [Wrap; 3] = [Wrap::ClampToEdge, Wrap::Repeat, Wrap::MirroredRepeat];

/// The program's PCF arm, on the CPU with the TPU's gather, gives texref's
/// percentage-closer result (compare every texel the filter reads, then
/// weight; dEQP's sampleLevelArray2DCompare) for every filter pair, wrap
/// mode, level of detail, reference and layer texref predicts -- 2D (one
/// layer) and 2D array (three) alike; and the words that ask for no per
/// texel compare are exactly the filters whose one texel is the result.
#[test]
fn the_pcf_arm_is_texrefs_percentage_closer_filter() {
    let lods = [-1.0f32, -0.25, 0.0, 0.3, 0.75, 1.0, 1.25, 1.6, 2.2, 2.75, 3.4, 4.0, 4.7, 7.0];
    let funcs = [CompareFunc::Less, CompareFunc::Gequal, CompareFunc::Lequal, CompareFunc::Greater];
    let mut checked = 0usize;
    let mut fractions = 0usize;
    for layers in [1u32, 3] {
        let t = chain(layers);
        let levels = t.levels.len() as u32;
        for min in MIN_FILTERS {
            for mag in [Filter::Nearest, Filter::Linear] {
                for (ws, wt) in WRAPS.iter().flat_map(|a| WRAPS.iter().map(move |b| (*a, *b))) {
                    let sp = Sampler { mag, min, wrap_s: ws, wrap_t: wt };
                    let word = filter_word(&sp, levels);
                    for lod in lods {
                        for k in 0..23 {
                            /* coordinates over [-1.4, 2.4], into the
                             * neighbouring wrap periods both ways */
                            let s = -1.4 + 3.8 * ((k * 7 % 23) as f32 + 0.37) / 23.0;
                            let tc = -1.4 + 3.8 * ((k * 11 % 23) as f32 + 0.61) / 23.0;
                            let layer = (k as usize) % layers as usize;
                            let dref = depth(3, k, 0, 0, 0);
                            for func in funcs {
                                let cmp = Compare { func, dref, clamp_ref: false };
                                let Ok(want) = texref::sample_layer_compare(
                                    &t,
                                    &sp,
                                    &cmp,
                                    layer,
                                    s,
                                    tc,
                                    texref::Lod::Explicit(lod),
                                ) else {
                                    continue;
                                };
                                let gather = |d: u32| tpu_gather(&t, &sp, layer, d, [s, tc]).map(|x| cmp.texel(x));
                                let size = |d: u32| [t.levels[d as usize].width, t.levels[d as usize].height];
                                let got = if word & 1 != 0 {
                                    pcf_model(word, lod, [s, tc], gather, size)
                                } else {
                                    /* the filtered depth's compare: the
                                     * TPU's one texel (NEAREST at the
                                     * nearest level) */
                                    let l = texref::levels(&t, sp.min, texref::Lod::Explicit(lod)).unwrap().0;
                                    let lv = &t.levels[l];
                                    cmp.texel(
                                        texref::sample_face(lv, layer, Filter::Nearest, &sp, s, tc)
                                            .expect("texref predicted the compare"),
                                    )
                                };
                                assert!(
                                    (got - want).abs() < 1e-4,
                                    "{sp:?} word {word:#x}, {layers} layer(s), layer {layer}, lod {lod}, \
                                     ({s}, {tc}), {func:?} {dref}: the program {got}, texref {want}"
                                );
                                checked += 1;
                                fractions += usize::from(want != 0.0 && want != 1.0);
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 50_000, "texref predicted {checked} look-ups");
    assert!(fractions > 10_000, "{fractions} of them are fractions: the weights are exercised");
}

/// MIRRORED_REPEAT needs no weights of its own: with the gather's taps in
/// index order, weights taken from the mirrored coordinate (1 - fract in a
/// mirrored period) would swap the two columns' weights and miss texref,
/// while the unwrapped coordinate's (what the program takes) meet it.
#[test]
fn mirrored_repeat_takes_the_unwrapped_coordinates_weights() {
    let t = chain(1);
    let sp =
        Sampler { mag: Filter::Linear, min: MinFilter::Linear, wrap_s: Wrap::MirroredRepeat, wrap_t: Wrap::Repeat };
    /* the depths themselves weighted, against texref's plain LINEAR blend:
     * the weights are the question, not the compare; s in the mirrored
     * period [1, 2) */
    let (s, tc) = (1.0 + 4.3 / 16.0, 2.7 / 8.0);
    let taps = tpu_gather(&t, &sp, 0, 0, [s, tc]).map(|x| x[0]);
    let want = texref::sample_layer(&t, &sp, 0, s, tc, texref::Lod::Explicit(0.0)).unwrap()[0];
    let unwrapped = level_pcf(taps, [s, tc], [16, 8], false);
    assert!((unwrapped - want).abs() < 1e-5, "unwrapped weights {unwrapped}, texref {want}");
    let mirrored_s = 1.0 - (s - s.floor());
    let mirrored = level_pcf(taps, [mirrored_s, tc], [16, 8], false);
    assert!((mirrored - want).abs() > 1e-3, "the mirrored coordinate's weights would give {mirrored}, texref {want}");
}

/* ---- the compiled program ------------------------------------------------- */

/// One shader through the online PowerVR chain: the closure on the code.
fn compile_with<T>(stage: Stage, src: &str, f: impl FnOnce(&[u8]) -> T) -> Result<T, String> {
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, stage, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = if stage == Stage::Fragment {
            compile_fragment(&l.module, &l.reflection, a)
        } else {
            compile_vertex(&l.module, &l.reflection, a)
        }
        .map_err(|e| format!("chain: {e:?}"))?;
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok(f(&image))
    })
    .unwrap()
}

/// Every instruction of a program, by name, with the `smp` fields a gather
/// is told by.
fn ops(image: &[u8]) -> (Vec<&'static str>, Vec<BTreeMap<&'static str, u32>>) {
    let mut names = Vec::new();
    let mut smps = Vec::new();
    let mut off = 0usize;
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            for o in ops_for(r, ph) {
                names.push(o.name);
                if o.name == "smp" {
                    smps.push(
                        ["sbmode", "chan", "lodm", "pplod", "tao"]
                            .iter()
                            .map(|n| (*n, r.get(n).unwrap_or(0)))
                            .collect(),
                    );
                }
            }
        }
        off += g.total;
    }
    (names, smps)
}

fn enum_value(field: &str, name: &str) -> u32 {
    yakogl::shaderc::online::powervr::isa_tables::ENUMS
        .iter()
        .find(|e| e.name == field)
        .and_then(|e| e.elems.iter().find(|(_, n)| *n == name))
        .map(|(v, _)| *v)
        .unwrap_or_else(|| panic!("{field} has no value {name}"))
}

const DECLS: &str = "uniform vec4 c;\nuniform vec4 g;\nuniform float l;\n";

fn fragment(sampler: &str, body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {sampler} s;\n{DECLS}\
         out vec4 o;\nvoid main() {{ {body} }}\n"
    )
}

fn vertex(sampler: &str, body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {sampler} s;\n{DECLS}\
         in vec4 a;\nout vec4 v;\nvoid main() {{ gl_Position = a; {body} }}\n"
    )
}

fn stacked(src: &str) -> String {
    src.replace("uniform highp", "uniform float pvr_layers_s;\nuniform highp")
}

/// The program's shape is the same for every filter and wrap mode (they are
/// the sampler's, read when the shader runs): the plain sample, then two
/// gathers -- `sbmode` rawdata, one channel, `lodm` replace -- carrying
/// `tao` on a native 2D array and not on a stacked one; the quad's
/// derivatives (`fdsx`, `fdsy`) only for a fragment shader's implicit level
/// or bias, none for `textureLod`, `textureGrad` or a vertex shader.
#[test]
fn a_shadow_look_up_gathers_at_two_levels() {
    let rawdata = enum_value("sbmode", "rawdata");
    let replace = enum_value("lodm", "replace");
    let cases: &[(&str, &str, bool, bool, bool)] = &[
        /* sampler, expression, native array, vertex, derivatives */
        ("sampler2DShadow", "texture(s, c.xyz)", false, false, true),
        ("sampler2DShadow", "texture(s, c.xyz, l)", false, false, true),
        ("sampler2DShadow", "textureProj(s, c)", false, false, true),
        ("sampler2DShadow", "textureLod(s, c.xyz, l)", false, false, false),
        ("sampler2DShadow", "textureGrad(s, c.xyz, g.xy, g.zw)", false, false, false),
        ("sampler2DShadow", "textureOffset(s, c.xyz, ivec2(3, -2))", false, false, true),
        ("sampler2DShadow", "texture(s, c.xyz)", false, true, false),
        ("sampler2DShadow", "textureLod(s, c.xyz, l)", false, true, false),
        ("sampler2DArrayShadow", "texture(s, c)", true, false, true),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", true, false, false),
        ("sampler2DArrayShadow", "texture(s, c)", false, false, true),
        ("sampler2DArrayShadow", "textureGradOffset(s, c, g.xy, g.zw, ivec2(1, -1))", false, false, false),
        ("sampler2DArrayShadow", "texture(s, c)", false, true, false),
    ];
    for (sampler, e, native, vs, derivatives) in cases {
        let src = if *vs {
            vertex(sampler, &format!("v = vec4({e});"))
        } else {
            fragment(sampler, &format!("o = vec4({e});"))
        };
        let src = if *sampler == "sampler2DArrayShadow" && !native { stacked(&src) } else { src };
        let stage = if *vs { Stage::Vertex } else { Stage::Fragment };
        let (names, smps) = with_native_array(*native, || {
            compile_with(stage, &src, ops).unwrap_or_else(|m| panic!("{sampler} {e}: {m}"))
        });
        assert_eq!(smps.len(), 3, "{sampler} {e} (native {native}, vertex {vs}): the plain sample and two gathers");
        let tao = u32::from(*native);
        assert_eq!(smps[0]["sbmode"], 0, "{e}: the plain sample first");
        for gather in &smps[1..] {
            assert_eq!(
                (gather["sbmode"], gather["chan"], gather["lodm"], gather["pplod"], gather["tao"]),
                (rawdata, 1, replace, 1, tao),
                "{sampler} {e} (native {native}, vertex {vs}): a gather at a replaced level"
            );
        }
        let quad = names.iter().filter(|n| matches!(**n, "fdsx" | "fdsy")).count();
        assert_eq!(quad > 0, *derivatives, "{sampler} {e} (native {native}, vertex {vs}): {quad} derivatives");
    }
    /* a cube: the plain sample and a gather per tap at each level, four
     * and four (tests/es3_pvr_pcf_cube.rs) */
    let fs = fragment("samplerCubeShadow", "o = vec4(texture(s, c));");
    let (_, smps) = with_native_array(false, || compile_with(Stage::Fragment, &fs, ops).unwrap());
    assert_eq!(smps.len(), 9, "a cube shadow look-up: the plain sample and eight gathers");
}

fn sampler_marker(name: &str) -> u32 {
    usc_exec::named(7, name, 99)
}

/// Our program for a fragment shader with the one sampler `s`, its
/// descriptor's image words the model's and its sampler meta words `meta`
/// (dwords 12 and 13), the uniforms `val`; the packed pixel and the level
/// words of the samples with a replaced level, in program order.
fn run(src: &str, native: bool, meta: [u32; 2], val: &dyn Fn(&str, u32) -> u32) -> (u32, Vec<u32>) {
    run_keyed(src, native, LodKey::NONE, meta, val)
}

/// [`run`] of the program compiled for the draw's sampler-state key `key`
/// (`LodKey::mip_free`: the variant for a sampler with one level to read).
fn run_keyed(src: &str, native: bool, key: LodKey, meta: [u32; 2], val: &dyn Fn(&str, u32) -> u32) -> (u32, Vec<u32>) {
    with_native_array(native, || {
        struct Back(LodKey);
        impl Drop for Back {
            fn drop(&mut self) {
                set_compile_lod_key(self.0);
            }
        }
        let _back = Back(set_compile_lod_key(key));
        usc_exec::set_smp_meta(meta);
        store::with_scratch(|a| {
            let _keep = store::begin_keep().expect("keep");
            let text = a.alloc_str(src).unwrap();
            let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| e.msg).unwrap();
            let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("refused: {e:?}"));
            // SAFETY: the record's code and uniform rows live in `keep`.
            let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
            let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
            let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
            let name_of = |n: &[core::ffi::c_char]| -> String {
                n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
            };
            let no_block = yakogl::shaderc::online::reflect::NO_BLOCK;
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            let mut samplers: Vec<&yakogl::shaderc::ShcUniform> =
                rows.iter().filter(|u| u.dword_off == no_block).collect();
            samplers.sort_by_key(|u| u.binding);
            assert_eq!(samplers.len(), 1, "one sampler");
            let marker = sampler_marker(&name_of(&samplers[0].name));
            inp.shared[0..4].copy_from_slice(&usc_exec::tex_state(marker));
            inp.shared[4..7].copy_from_slice(&usc_exec::tex_meta(marker));
            inp.shared[12..14].copy_from_slice(&meta);
            for u in rows.iter().filter(|u| u.dword_off != no_block) {
                for k in 0..u.dwords as u32 {
                    inp.shared[20 + u.dword_off as usize + k as usize] = val(&name_of(&u.name), k);
                }
            }
            let _ = usc_exec::take_levels();
            let px = *usc_exec::run_binary(&image, &inp, true).expect("ours runs").get(&0).expect("a pixel");
            (px, usc_exec::take_levels())
        })
        .unwrap()
    })
}

/// The filter words the byte-model runs take: every filter pair over a
/// chain of `levels` (the back end's words for them), and a few more.
fn words(levels: u32) -> Vec<u32> {
    let mut w: Vec<u32> = MIN_FILTERS
        .iter()
        .flat_map(|min| [Filter::Nearest, Filter::Linear].map(move |mag| (*min, mag)))
        .map(|(min, mag)| filter_word(&Sampler { mag, min, wrap_s: Wrap::Repeat, wrap_t: Wrap::Repeat }, levels))
        .filter(|w| *w & 1 != 0)
        .collect();
    w.sort_unstable();
    w.dedup();
    w
}

/// The compiled programs compute `pcf_model`: on a 2D sampler under
/// `textureLod`, `textureGrad`, a bias and the implicit level (the byte
/// model's derivatives, `fdsx` and `fdsy`, are fixed functions of their
/// operand), on a native 2D array and on a stacked one, for every filter
/// word over a chain of five levels: the two gathers read the levels the
/// model picks, and the pixel is the model's result. The level-of-detail
/// values sit away from the level boundaries, where the program's `flog`
/// and the model's log2 could round to different sides.
#[test]
fn the_program_computes_the_model_for_every_filter() {
    let marker = sampler_marker("s");
    let state = usc_exec::tex_state(marker);
    let size = |d: u32| usc_exec::tex_size_2d(state, d);
    let [w0, h0] = size(0);
    let (u, v) = (0.3137f32, 0.7712f32);
    /* (sampler, expression, native) and how the program's level of detail
     * follows from the uniforms */
    #[derive(Clone, Copy, Debug)]
    enum Lod {
        Explicit,
        Grad,
        Bias,
        Implicit,
    }
    let forms: &[(&str, &str, bool, Lod)] = &[
        ("sampler2DShadow", "textureLod(s, c.xyz, l)", false, Lod::Explicit),
        ("sampler2DShadow", "textureGrad(s, c.xyz, g.xy, g.zw)", false, Lod::Grad),
        ("sampler2DShadow", "texture(s, c.xyz, l)", false, Lod::Bias),
        ("sampler2DShadow", "texture(s, c.xyz)", false, Lod::Implicit),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", true, Lod::Grad),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", false, Lod::Grad),
    ];
    /* the gradients' length in texels, 2^lambda, for chosen lambdas */
    let lambdas = [-0.6f32, 0.2, 0.7, 1.3, 1.8, 2.6, 3.3, 6.0];
    let layers = 4.0f32;
    let mut runs = 0;
    for (sampler, e, native, how) in forms {
        let array = *sampler == "sampler2DArrayShadow";
        let src = fragment(sampler, &format!("o = vec4({e});"));
        let src = if array && !native { stacked(&src) } else { src };
        for word in words(5) {
            for lambda in lambdas {
                /* the uniforms that make the program's level of detail
                 * `lambda` (or, for the bias and the implicit level, the
                 * model's level of detail from them) */
                let gx = lambda.exp2() / w0 as f32;
                let (cvec, gvec, lval) = match how {
                    Lod::Explicit => ([u, v, 0.0, 0.0], [0.0; 4], lambda),
                    Lod::Grad => ([u, v, 0.0, 0.0], [gx, 0.0, 0.0, gx * 0.5 * w0 as f32 / h0 as f32], 0.0),
                    Lod::Bias => ([u, v, 0.0, 0.0], [0.0; 4], lambda),
                    Lod::Implicit => ([u, v, 0.0, 0.0], [0.0; 4], 0.0),
                };
                let model_lambda = match how {
                    Lod::Explicit => lambda,
                    Lod::Grad => {
                        /* a stacked array's layer is 1 / layers of the
                         * image's height */
                        let hf = if array && !native { h0 as i32 as f32 * (1.0 / layers) } else { h0 as i32 as f32 };
                        let len = |du: f32, dv: f32| {
                            let (a, b) = (du * w0 as i32 as f32, dv * hf);
                            b * b + a * a
                        };
                        len(gvec[0], gvec[1]).max(len(gvec[2], gvec[3])).log2() * 0.5
                    }
                    Lod::Bias | Lod::Implicit => {
                        let d = |op: &str, x: f32| f32::from_bits(usc_exec::alu(op, &[x.to_bits()]).unwrap());
                        let len = |op: &str| {
                            let (a, b) = (d(op, cvec[0]) * w0 as i32 as f32, d(op, cvec[1]) * h0 as i32 as f32);
                            b * b + a * a
                        };
                        let l2 = len("fdsx").max(len("fdsy")).log2();
                        if matches!(how, Lod::Bias) {
                            l2 * 0.5 + lval
                        } else {
                            l2 * 0.5
                        }
                    }
                };
                let ([d1, d2], _, _) = pcf_levels(word, model_lambda);
                /* where the texels sampled are, per form: the coordinate
                 * and the texture of a level */
                let layer = 2u32;
                let c_lanes = if array { [u, v, layer as f32, 0.0] } else { [u, v, 0.0, 0.0] };
                let uv = if array && !native {
                    let (su, sv) = usc_exec::array_uv(
                        state,
                        layers.to_bits(),
                        [u.to_bits(), v.to_bits(), (layer as f32).to_bits()],
                    );
                    [f32::from_bits(su), f32::from_bits(sv)]
                } else {
                    [u, v]
                };
                let texture = |d: f32| {
                    let m = usc_exec::marker_at_level(marker, d.to_bits());
                    if array && *native {
                        usc_exec::marker_at_layer(m, layer)
                    } else {
                        m
                    }
                };
                let taps = |d: f32| {
                    usc_exec::gather_model(texture(d), uv[0].to_bits(), uv[1].to_bits(), [0, 0]).map(f32::from_bits)
                };
                /* a reference between the first level's middle depths */
                let mut sorted = taps(d1);
                sorted.sort_by(f32::total_cmp);
                let dref = (sorted[1] + sorted[2]) * 0.5;
                let lanes = if array { [c_lanes[0], c_lanes[1], c_lanes[2], dref] } else { [u, v, dref, 1.0] };
                let val = |n: &str, k: u32| -> u32 {
                    match n {
                        "c" => lanes[k as usize].to_bits(),
                        "g" => gvec[k as usize].to_bits(),
                        "l" => lval.to_bits(),
                        "pvr_layers_s" => layers.to_bits(),
                        _ => 0,
                    }
                };
                for op in [1u32, 6] {
                    let (px, levels) = run(&src, *native, [op, word], &val);
                    let n = levels.len();
                    assert!(n >= 2, "{e}: the gathers' levels: {levels:?}");
                    assert_eq!(
                        [f32::from_bits(levels[n - 2]), f32::from_bits(levels[n - 1])],
                        [d1, d2],
                        "{sampler} {e} native {native} word {word:#x} lambda {model_lambda}: the gathers' levels"
                    );
                    let cmp = |x: f32| {
                        let holds =
                            (op & 1 != 0 && dref < x) || (op & 2 != 0 && dref == x) || (op & 4 != 0 && x < dref);
                        if holds {
                            1.0
                        } else {
                            0.0
                        }
                    };
                    let want = pcf_model(word, model_lambda, uv, |d| taps(d as f32).map(cmp), size);
                    let want = (want.clamp(0.0, 1.0) * 255.0).round() as u32;
                    assert!(
                        (px & 0xff).abs_diff(want) <= 1,
                        "{sampler} {e} native {native} word {word:#x} lambda {model_lambda} op {op}: \
                         ours {}, the model {want}",
                        px & 0xff
                    );
                    runs += 1;
                }
            }
        }
    }
    assert!(runs > 300, "{runs} runs");
}

/// The LINEAR variant for a sampler with one level to read
/// (`LodKey::mip_free`, which the GL core sets for a shadow sampler only
/// when its minification and magnification filters are the same within
/// the level and the compare mode is on, and `LodKey::shadow_linear`)
/// computes `pcf_model` too, with one gather at level 0, no plain sample
/// and no level of detail: on a 2D sampler under every level-of-detail
/// form, on a native 2D array and on a stacked one, for every such filter
/// word over one level and over a chain the filter does not use. Without
/// the one-level form the program gathers twice; without `shadow_linear`
/// it also samples the plain depth (textureLod's sample has a replaced
/// level too).
#[test]
fn the_one_level_variant_computes_the_model_with_one_gather() {
    let marker = sampler_marker("s");
    let state = usc_exec::tex_state(marker);
    let size = |d: u32| usc_exec::tex_size_2d(state, d);
    let (u, v) = (0.3137f32, 0.7712f32);
    let forms: &[(&str, &str, bool)] = &[
        ("sampler2DShadow", "textureLod(s, c.xyz, l)", false),
        ("sampler2DShadow", "textureGrad(s, c.xyz, g.xy, g.zw)", false),
        ("sampler2DShadow", "texture(s, c.xyz, l)", false),
        ("sampler2DShadow", "texture(s, c.xyz)", false),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", true),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", false),
    ];
    /* the filters the key allows: no mipmap filter in use, and the same
     * filter within the level both ways (bits 1 and 2 of the word) */
    let one_level: Vec<u32> = [words(1), words(5)]
        .concat()
        .into_iter()
        .filter(|w| w & (8 | 16) == 0 && (w & 2 != 0) == (w & 4 != 0))
        .collect();
    /* NEAREST both ways takes no compare per texel (bit 0 clear) */
    assert_eq!(one_level, [0x1, 0x401], "LINEAR both ways, over one level and over five");
    let key = LodKey { mip_free: 1, shadow_linear: 1, ..LodKey::NONE };
    let layers = 4.0f32;
    let mut runs = 0;
    for (sampler, e, native) in forms {
        let array = *sampler == "sampler2DArrayShadow";
        let src = fragment(sampler, &format!("o = vec4({e});"));
        let src = if array && !native { stacked(&src) } else { src };
        for &word in &one_level {
            for lambda in [-0.6f32, 0.7, 2.6, 6.0] {
                let layer = 2u32;
                let uv = if array && !native {
                    let (su, sv) = usc_exec::array_uv(
                        state,
                        layers.to_bits(),
                        [u.to_bits(), v.to_bits(), (layer as f32).to_bits()],
                    );
                    [f32::from_bits(su), f32::from_bits(sv)]
                } else {
                    [u, v]
                };
                let texture = |d: f32| {
                    let m = usc_exec::marker_at_level(marker, d.to_bits());
                    if array && *native {
                        usc_exec::marker_at_layer(m, layer)
                    } else {
                        m
                    }
                };
                let taps = |d: f32| {
                    usc_exec::gather_model(texture(d), uv[0].to_bits(), uv[1].to_bits(), [0, 0]).map(f32::from_bits)
                };
                let mut sorted = taps(0.0);
                sorted.sort_by(f32::total_cmp);
                let dref = (sorted[1] + sorted[2]) * 0.5;
                let gx = lambda.exp2() / size(0)[0] as f32;
                let lanes = if array { [u, v, layer as f32, dref] } else { [u, v, dref, 1.0] };
                let val = |n: &str, k: u32| -> u32 {
                    match n {
                        "c" => lanes[k as usize].to_bits(),
                        "g" => [gx, 0.0, 0.0, gx][k as usize].to_bits(),
                        "l" => lambda.to_bits(),
                        "pvr_layers_s" => layers.to_bits(),
                        _ => 0,
                    }
                };
                for op in [1u32, 6] {
                    /* the levels of the samples with a replaced level: the
                     * gathers, after textureLod's own sample */
                    let (px, levels) = run_keyed(&src, *native, key, [op, word], &val);
                    let (full_px, full_levels) = run(&src, *native, [op, word], &val);
                    assert_eq!(levels, [0.0f32.to_bits()], "{sampler} {e} native {native}: one gather, at level 0");
                    /* and the plain sample's level word: textureLod's or the bias */
                    assert_eq!(full_levels.len() - 2, usize::from(e.ends_with(", l)")), "the base program's");
                    let cmp = |x: f32| {
                        let holds =
                            (op & 1 != 0 && dref < x) || (op & 2 != 0 && dref == x) || (op & 4 != 0 && x < dref);
                        if holds {
                            1.0
                        } else {
                            0.0
                        }
                    };
                    /* any level of detail: the word picks level 0 */
                    let want = pcf_model(word, lambda, uv, |d| taps(d as f32).map(cmp), size);
                    let want = (want.clamp(0.0, 1.0) * 255.0).round() as u32;
                    assert!(
                        (px & 0xff).abs_diff(want) <= 1,
                        "{sampler} {e} native {native} word {word:#x} lambda {lambda} op {op}: ours {}, the model \
                         {want}",
                        px & 0xff
                    );
                    assert_eq!(px, full_px, "{sampler} {e} native {native} word {word:#x}: the base program's pixel");
                    runs += 1;
                }
            }
        }
    }
    assert_eq!(runs, 6 * 2 * 4 * 2, "runs");
}

/// The NEAREST variant for a sampler with one level to read
/// (`LodKey::mip_free` without `LodKey::shadow_linear`: NEAREST both ways,
/// the compare mode on) is the plain sample and its one compare, with no
/// gather: its pixel is the base program's, whose filter word 0 takes the
/// plain compare, on a 2D sampler under every level-of-detail form, on a
/// native 2D array and on a stacked one. Without `shadow_linear` the
/// variant also gathers (the LINEAR arm beside the plain one).
#[test]
fn the_nearest_variant_is_the_plain_compare_alone() {
    let marker = sampler_marker("s");
    let state = usc_exec::tex_state(marker);
    let (u, v) = (0.3137f32, 0.7712f32);
    let forms: &[(&str, &str, bool)] = &[
        ("sampler2DShadow", "textureLod(s, c.xyz, l)", false),
        ("sampler2DShadow", "textureGrad(s, c.xyz, g.xy, g.zw)", false),
        ("sampler2DShadow", "texture(s, c.xyz, l)", false),
        ("sampler2DShadow", "texture(s, c.xyz)", false),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", true),
        ("sampler2DArrayShadow", "textureGrad(s, c, g.xy, g.zw)", false),
    ];
    /* NEAREST both ways over one level: no compare per texel */
    let word = filter_word(
        &Sampler { mag: Filter::Nearest, min: MinFilter::Nearest, wrap_s: Wrap::Repeat, wrap_t: Wrap::Repeat },
        1,
    );
    assert_eq!(word, 0);
    let key = LodKey { mip_free: 1, ..LodKey::NONE };
    let layers = 4.0f32;
    let mut seen = [false; 2];
    let mut runs = 0;
    for (sampler, e, native) in forms {
        let array = *sampler == "sampler2DArrayShadow";
        let src = fragment(sampler, &format!("o = vec4({e});"));
        let src = if array && !native { stacked(&src) } else { src };
        let layer = 2u32;
        let uv = if array && !native {
            let (su, sv) =
                usc_exec::array_uv(state, layers.to_bits(), [u.to_bits(), v.to_bits(), (layer as f32).to_bits()]);
            [f32::from_bits(su), f32::from_bits(sv)]
        } else {
            [u, v]
        };
        let mut texture = usc_exec::marker_at_level(marker, 0);
        if array && *native {
            texture = usc_exec::marker_at_layer(texture, layer);
        }
        let mut taps = usc_exec::gather_model(texture, uv[0].to_bits(), uv[1].to_bits(), [0, 0]).map(f32::from_bits);
        taps.sort_by(f32::total_cmp);
        /* a reference below, between and above the footprint's depths */
        for dref in [taps[0] - 1.0, (taps[1] + taps[2]) * 0.5, taps[3] + 1.0] {
            let lanes = if array { [u, v, layer as f32, dref] } else { [u, v, dref, 1.0] };
            let val = |n: &str, k: u32| -> u32 {
                match n {
                    "c" => lanes[k as usize].to_bits(),
                    "g" => [0.01f32, 0.0, 0.0, 0.01][k as usize].to_bits(),
                    "l" => 0.0f32.to_bits(),
                    "pvr_layers_s" => layers.to_bits(),
                    _ => 0,
                }
            };
            for op in [1u32, 6] {
                let (px, levels) = run_keyed(&src, *native, key, [op, word], &val);
                let (full_px, full_levels) = run(&src, *native, [op, word], &val);
                /* the plain sample's level word: textureLod's or the bias */
                let lod = usize::from(e.ends_with(", l)"));
                assert_eq!(levels.len(), lod, "{sampler} {e} native {native}: no gather, {levels:?}");
                assert_eq!(full_levels.len(), lod + 2, "{sampler} {e} native {native}: the base program gathers");
                assert_eq!(px, full_px, "{sampler} {e} native {native} dref {dref} op {op}: the base program's pixel");
                match px & 0xff {
                    0 => seen[0] = true,
                    255 => seen[1] = true,
                    other => panic!("{sampler} {e} native {native}: one compare is 0 or 1, not {other}"),
                }
                runs += 1;
            }
        }
    }
    assert_eq!(seen, [true, true], "both outcomes");
    assert_eq!(runs, 6 * 3 * 2, "runs");
}

/// The variants with the compare function in the key too
/// (`LodKey::compare_func`, as the GL core keys the function bound at the
/// draw): each of the six functions it keys (LESS .. GEQUAL; NEVER and
/// ALWAYS stay read when the shader runs) compiled as one float compare
/// gives the pixel of the same variant with the function read
/// from sampler meta dword 12 when the shader runs (`alphatst`), and the
/// model's, for the LINEAR variant (the compare per texel of one gather)
/// and the NEAREST one (the plain sample's compare), on a 2D sampler, a
/// native 2D array and a stacked one. The references: a texel's own depth,
/// the float just below it and the float just above it, so equality and
/// both orders are on the edge. Then the fixed-point clamp (ES 3.0.6
/// 3.8.15.1, dword 12 bit 3): a footprint with a texel of depth 0.0 and the
/// reference -0.25, which compares as 0.0 with the bit and as -0.25 without
/// it. The keyed variant's dword 12 holds another function in bits 0..2
/// (7 - f): it must compare by the key's.
///
/// Revert check: with `shadow_compare` taking the function from dword 12
/// whatever the key says, every keyed pixel is 7 - f's and the test fails.
#[test]
fn a_keyed_compare_function_gives_the_pixel_of_the_function_read_at_run_time() {
    let marker = sampler_marker("s");
    let state = usc_exec::tex_state(marker);
    let size = |d: u32| usc_exec::tex_size_2d(state, d);
    const FIXED: u32 = 8;
    const GL_NEVER: u32 = 0x0200;
    let below = |x: f32| if x > 0.0 { f32::from_bits(x.to_bits() - 1) } else { -f32::from_bits(1) };
    let above = |x: f32| f32::from_bits(x.to_bits() + 1);
    let holds = |f: u32, r: f32, d: f32| (f & 1 != 0 && r < d) || (f & 2 != 0 && r == d) || (f & 4 != 0 && r > d);
    let cmp = |f: u32, r: f32| move |d: f32| if holds(f, r, d) { 1.0f32 } else { 0.0 };
    /* (u, v) of a texel of depth 0.0 at level 0, 0.6 of a texel past its
     * corner, so that the plain sample reads it and it is the first tap of
     * the gather's footprint */
    let zero = (0..64u32 * 64)
        .map(|k| ((k % 64) as f32, (k / 64) as f32))
        .map(|(i, j)| [(i + 0.6) / 64.0, (j + 0.6) / 64.0])
        .find(|uv| usc_exec::sample_model(marker, uv[0].to_bits(), uv[1].to_bits(), 0) == 0)
        .expect("a texel of depth 0.0");
    /* another texel, 0.6 past its corner too */
    let other = [20.6 / 64.0, 49.6 / 64.0];
    let forms: &[(&str, bool, [f32; 2])] = &[
        ("sampler2DShadow", false, other),
        ("sampler2DShadow", false, zero),
        ("sampler2DArrayShadow", true, other),
        ("sampler2DArrayShadow", false, other),
    ];
    let layers = 4.0f32;
    let layer = 2u32;
    let mut runs = 0;
    let mut outcomes = [false; 2];
    for &(sampler, native, [u, v]) in forms {
        let array = sampler == "sampler2DArrayShadow";
        let src = fragment(sampler, if array { "o = vec4(texture(s, c));" } else { "o = vec4(texture(s, c.xyz));" });
        let src = if array && !native { stacked(&src) } else { src };
        let uv = if array && !native {
            let (su, sv) =
                usc_exec::array_uv(state, layers.to_bits(), [u.to_bits(), v.to_bits(), (layer as f32).to_bits()]);
            [f32::from_bits(su), f32::from_bits(sv)]
        } else {
            [u, v]
        };
        let texture = if array && native { usc_exec::marker_at_layer(marker, layer) } else { marker };
        let taps = usc_exec::gather_model(texture, uv[0].to_bits(), uv[1].to_bits(), [0, 0]).map(f32::from_bits);
        let plain = f32::from_bits(usc_exec::sample_model(texture, uv[0].to_bits(), uv[1].to_bits(), 0));
        for (linear, word) in [(0, 0), (1, 1)] {
            /* (reference, dword 12 bit 3): at the depth NEAREST compares,
             * or the first tap's for LINEAR */
            let refs: Vec<(f32, u32)> = if [u, v] == zero {
                assert_eq!((plain, taps[0]), (0.0, 0.0), "the texel of depth 0.0");
                vec![(-0.25, FIXED), (-0.25, 0)]
            } else {
                let d = if linear == 1 { taps[0] } else { plain };
                vec![(d, FIXED), (below(d), FIXED), (above(d), FIXED), (d, 0)]
            };
            for &(dref, fixed) in &refs {
                let lanes = if array { [u, v, layer as f32, dref] } else { [u, v, dref, 1.0] };
                let val = |n: &str, k: u32| -> u32 {
                    match n {
                        "c" => lanes[k as usize].to_bits(),
                        "pvr_layers_s" => layers.to_bits(),
                        _ => 0,
                    }
                };
                let r = if fixed != 0 { dref.clamp(0.0, 1.0) } else { dref };
                for f in 1..7u32 {
                    let what =
                        format!("{sampler} native {native} linear {linear} function {f} dref {dref} fixed {fixed}");
                    let generic = LodKey { mip_free: 1, shadow_linear: linear, ..LodKey::NONE };
                    let keyed = LodKey { compare_func: LodKey::compare_func_of(0, GL_NEVER + f), ..generic };
                    let (want_px, want_levels) = run_keyed(&src, native, generic, [f | fixed, word], &val);
                    let (px, levels) = run_keyed(&src, native, keyed, [(7 - f) | fixed, word], &val);
                    assert_eq!(px, want_px, "{what}: the pixel of the function read when the shader runs");
                    assert_eq!(levels, want_levels, "{what}: the same samples");
                    let want = if linear == 1 {
                        pcf_model(word, 0.0, uv, |_| taps.map(cmp(f, r)), size)
                    } else {
                        cmp(f, r)(plain)
                    };
                    let want = (want.clamp(0.0, 1.0) * 255.0).round() as u32;
                    assert!((px & 0xff).abs_diff(want) <= 1, "{what}: ours {}, the model {want}", px & 0xff);
                    if linear == 0 {
                        outcomes[usize::from(px & 0xff != 0)] = true;
                    }
                    runs += 1;
                }
            }
        }
    }
    assert_eq!(outcomes, [true, true], "both outcomes of one compare");
    assert_eq!(runs, (4 + 2 + 4 + 4) * 2 * 6, "runs");
}

/* ---- the gather sampler of a native 2D array ------------------------------ */

/// The descriptor of a native 2D array (`GLES_TEXTYPE_2D_ARRAY_TWIDDLED`)
/// carries Mesa's gather sampler in dwords 16..19
/// (`pvr_sampler_descriptor.gather_words`, built at pvr_arch_sampler.c:220-232
/// and read by pco's `nir_load_smp_state_pco(.flags = tg4)`): SAMPLER_WORD0
/// of dwords 8 and 9 with `mipfilter` (bit 40) off and `magfilter` (bits
/// 36..37) and `minfilter` (38..39) LINEAR (1), every other field -- the
/// address modes, minlod, maxlod, dadjust -- the sampler's own, and
/// SAMPLER_WORD1 (dwords 10, 11) copied. That is what a PCF gather at a
/// replaced level wants whatever the bind's filters are, and what the
/// mipmap PCF of a 2D array needs on the AM62P (texture.shadow 2d_array
/// linear_mipmap_*, pixel case PM1), for every filter the one shadow
/// program serves. The 2D and stacked-array binds carry the same gather
/// sampler (G-POINT, G-MIP: docs/notes/pvr-shadow-es3.md section 4).
#[test]
fn a_native_array_descriptor_carries_the_gather_sampler() {
    use yakogl::backend::*;
    use yakogl::pvr::backend::texture_descriptor;
    const MAG: u32 = 3 << 4; /* SAMPLER_WORD0 [36:37], in the high dword */
    const MIN: u32 = 3 << 6; /* [38:39] */
    const MIP: u32 = 1 << 8; /* [40] */
    const LINEAR: u32 = 1 << 4 | 1 << 6;
    let bind = |type_: GlesTexType, mag: u8, min: u8, mip: u8, levels: u8, wrap: GlesWrap| GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_,
        base_gpu: 0x1_0000_0000,
        width: 32,
        height: 32,
        stride_texels: 32,
        layers: 4,
        bytes: 4 * 8192,
        linear_filter: mag,
        min_linear: min,
        mip_filter: mip,
        mip_levels: levels,
        wrap_s: wrap,
        wrap_t: wrap,
        compare_op: 1,
        ..GlesTextureBind::ZERO
    };
    let mut seen = 0;
    for wrap in [GLES_WRAP_REPEAT, GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_CLAMP_TO_EDGE] {
        for (mag, min, mip, levels) in
            (0..2u8).flat_map(|mag| (0..2u8).flat_map(move |min| (0..3u8).map(move |mip| (mag, min, mip, 6u8))))
        {
            let w = texture_descriptor(&bind(GLES_TEXTYPE_2D_ARRAY_TWIDDLED, mag, min, mip, levels, wrap));
            let what = format!("mag {mag} min {min} mip {mip} wrap {wrap}");
            assert_eq!(w[16], w[8], "{what}: the low dword (dadjust, minlod, maxlod's low bits) is the sampler's");
            assert_eq!(w[17], (w[9] & !(MAG | MIN | MIP)) | LINEAR, "{what}: LINEAR both ways, no mipmap filter");
            assert_eq!(w[18..20], w[10..12], "{what}: SAMPLER_WORD1 copied");
            /* the sampler's own words are what they were */
            assert_eq!(w[9] & MIP != 0, mip == 2, "{what}: the sampler's mipfilter");
            assert_eq!((w[9] & MAG) >> 4, u32::from(mag), "{what}: the sampler's magfilter");
            assert_eq!((w[9] & MIN) >> 6, u32::from(min), "{what}: the sampler's minfilter");
            seen += 1;
        }
    }
    assert_eq!(seen, 36);

    /* the PM1 binds, word for word: LINEAR_MIPMAP_LINEAR and
     * LINEAR_MIPMAP_NEAREST over six levels, CLAMP_TO_EDGE (dEQP's
     * texture.shadow 2d_array cases). maxlod 5.0 = 320 (u4.6) at [23:32],
     * dadjust ZERO at [0:12]; the gather differs from the sampler in the
     * mipmap filter alone when the bind is LINEAR both ways. */
    let trilinear = texture_descriptor(&bind(GLES_TEXTYPE_2D_ARRAY_TWIDDLED, 1, 1, 2, 6, GLES_WRAP_CLAMP_TO_EDGE));
    let maxlod = |lo: u32, hi: u32| (lo >> 23 | hi << 9) & 0x3ff;
    assert_eq!(maxlod(trilinear[8], trilinear[9]), 320);
    assert_eq!(maxlod(trilinear[16], trilinear[17]), 320, "the gather keeps the LOD clamp");
    assert_eq!(trilinear[17], trilinear[9] & !MIP);
    assert_ne!(trilinear[9] & MIP, 0);
    let nearest_level = texture_descriptor(&bind(GLES_TEXTYPE_2D_ARRAY_TWIDDLED, 1, 1, 1, 6, GLES_WRAP_CLAMP_TO_EDGE));
    assert_eq!(nearest_level[16..20], nearest_level[8..12], "LINEAR_MIPMAP_NEAREST: the sampler's words already");
    assert_eq!(nearest_level[16..20], trilinear[16..20], "one gather sampler for both mipmap filters");
    /* the passing 2d_array.linear bind (one level walked) has it too: the
     * program is one for every filter */
    let linear = texture_descriptor(&bind(GLES_TEXTYPE_2D_ARRAY_TWIDDLED, 1, 1, 0, 1, GLES_WRAP_CLAMP_TO_EDGE));
    assert_eq!(linear[16..20], linear[8..12]);
    assert_eq!(maxlod(linear[16], linear[17]), 0);

    /* the 2D and stacked-array binds carry it too: every gather reads it
     * (docs/notes/pvr-shadow-es3.md section 4; tests/pvr_shadow_gather.rs) */
    for type_ in [GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY] {
        for mip in 0..3 {
            let w = texture_descriptor(&bind(type_, 1, 1, mip, 6, GLES_WRAP_CLAMP_TO_EDGE));
            assert_eq!(w[16], w[8], "type {type_} mip {mip}");
            assert_eq!(w[17], w[9] & !MIP, "type {type_} mip {mip}: LINEAR both ways already, no mipmap filter");
            assert_eq!(w[18..20], w[10..12], "type {type_} mip {mip}");
        }
    }
}

/* ---- the gather sampler of a native cube ---------------------------------- */

/// The native cube (`GLES_TEXTYPE_CUBE_TWIDDLED_PROBE`, gl::native_cube)
/// carries the same gather sampler in dwords 16..19 as the native 2D array
/// above: SAMPLER_WORD0 with `mipfilter` off and both filters LINEAR,
/// everything else the sampler's, SAMPLER_WORD1 copied. A cube PCF gather at
/// a replaced level reads it (pco's `tg4` sampler state; the AM62P's
/// texture.shadow.cube.linear_mipmap_linear.less_depth_component16 is the
/// case that needs it). For each filter and wrap mode the cube's gather
/// words are the 2D array's, and the 2D array's are pinned word for word so
/// that the cube's side cannot move them.
#[test]
fn a_native_cube_descriptor_carries_the_gather_sampler() {
    use yakogl::backend::*;
    use yakogl::pvr::backend::texture_descriptor;
    const MAG: u32 = 3 << 4; /* SAMPLER_WORD0 [36:37], in the high dword */
    const MIN: u32 = 3 << 6; /* [38:39] */
    const MIP: u32 = 1 << 8; /* [40] */
    const LINEAR: u32 = 1 << 4 | 1 << 6;
    let maxlod = |lo: u32, hi: u32| (lo >> 23 | hi << 9) & 0x3ff;
    /* a 32x32 depth cube with its full chain (six levels), one face 4 KiB
     * aligned as gl::native_cube lays it out */
    let cube = |mag: u8, min: u8, mip: u8, wrap: GlesWrap| GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: GLES_TEXTYPE_CUBE_TWIDDLED_PROBE,
        base_gpu: 0x1_0000_0000,
        width: 32,
        height: 32,
        stride_texels: 32,
        bytes: 6 * 8192,
        linear_filter: mag,
        min_linear: min,
        mip_filter: mip,
        mip_levels: 6,
        wrap_s: wrap,
        wrap_t: wrap,
        compare_op: 1,
        ..GlesTextureBind::ZERO
    };
    let array = |mag: u8, min: u8, mip: u8, wrap: GlesWrap| GlesTextureBind {
        type_: GLES_TEXTYPE_2D_ARRAY_TWIDDLED,
        layers: 4,
        bytes: 4 * 8192,
        ..cube(mag, min, mip, wrap)
    };
    let mut seen = 0;
    for wrap in [GLES_WRAP_REPEAT, GLES_WRAP_MIRRORED_REPEAT, GLES_WRAP_CLAMP_TO_EDGE] {
        for (mag, min, mip) in
            (0..2u8).flat_map(|mag| (0..2u8).flat_map(move |min| (0..3u8).map(move |mip| (mag, min, mip))))
        {
            let w = texture_descriptor(&cube(mag, min, mip, wrap));
            let what = format!("cube mag {mag} min {min} mip {mip} wrap {wrap}");
            assert_eq!(w[0] & 7, 3, "{what}: TEXTYPE_CUBE");
            assert_eq!(w[16], w[8], "{what}: the low dword (dadjust, minlod, maxlod's low bits) is the sampler's");
            assert_eq!(w[17], (w[9] & !(MAG | MIN | MIP)) | LINEAR, "{what}: LINEAR both ways, no mipmap filter");
            assert_eq!(w[18..20], w[10..12], "{what}: SAMPLER_WORD1 copied");
            /* the sampler's own words are what they were */
            assert_eq!(w[9] & MIP != 0, mip == 2, "{what}: the sampler's mipfilter");
            assert_eq!((w[9] & MAG) >> 4, u32::from(mag), "{what}: the sampler's magfilter");
            assert_eq!((w[9] & MIN) >> 6, u32::from(min), "{what}: the sampler's minfilter");
            /* the native 2D array's gather sampler, for the same bind */
            let a = texture_descriptor(&array(mag, min, mip, wrap));
            assert_eq!(w[16..20], a[16..20], "{what}: the native 2D array's gather words");
            seen += 1;
        }
    }
    assert_eq!(seen, 36);

    /* the failing board case's bind: LINEAR_MIPMAP_LINEAR over six levels,
     * CLAMP_TO_EDGE. The sampler walks the chain with its mipmap filter;
     * the gather keeps the LOD clamp (maxlod 5.0 = 320, u4.6) and drops the
     * mipmap filter alone. */
    let trilinear = texture_descriptor(&cube(1, 1, 2, GLES_WRAP_CLAMP_TO_EDGE));
    assert_ne!(trilinear[9] & MIP, 0, "the cube sampler's mipmap filter");
    assert_eq!(maxlod(trilinear[8], trilinear[9]), 320);
    assert_eq!(maxlod(trilinear[16], trilinear[17]), 320, "the gather keeps the LOD clamp");
    assert_eq!(trilinear[17], trilinear[9] & !MIP);
    let nearest_level = texture_descriptor(&cube(1, 1, 1, GLES_WRAP_CLAMP_TO_EDGE));
    assert_eq!(nearest_level[16..20], trilinear[16..20], "one gather sampler for both mipmap filters");

    /* the native 2D array's words for the same bind, pinned: the cube's
     * gather does not move them */
    let a = texture_descriptor(&array(1, 1, 2, GLES_WRAP_CLAMP_TO_EDGE));
    assert_eq!(a[8..12], PINNED_ARRAY_SAMPLER, "the native 2D array's sampler words");
    assert_eq!(a[16..20], PINNED_ARRAY_GATHER, "the native 2D array's gather words");
}
/// The native 2D array's LINEAR_MIPMAP_LINEAR CLAMP_TO_EDGE sampler words
/// (dwords 8..11) over six levels, as cc7e8748 and 66d2faaf pack them.
const PINNED_ARRAY_SAMPLER: [u32; 4] = [0xa000_0fff, 0x0200_2550, 0, 0];
/// Its gather words (dwords 16..19): the same, the mipmap filter (bit 40) off.
const PINNED_ARRAY_GATHER: [u32; 4] = [0xa000_0fff, 0x0200_2450, 0, 0];
