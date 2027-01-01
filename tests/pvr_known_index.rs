// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A uniform array read at an index the PowerVR compiler knows is a direct
//! read (issue #1199): once a loop is expanded its index is a number, and
//! `u[i]` needs no clamp, no index register and no copy
//! (`powervr/unroll.rs`, `Rules::KnownIndex`).
//!
//! Every shader runs on the byte model (tests/usc_exec) and its pixel, an
//! R32F target's 32 bits, is compared with the IR interpreter's
//! (tests/usc_exec/ir.rs), which runs the loops as loops. The arithmetic is
//! on small whole numbers, so a fused product cannot round differently.
//! Whether a read is indexed is read from the selected program: an indexed
//! read writes index register 0.
//!
//! The `continue` cases are loops the compiler expands although they leave on
//! data (one with a loop inside, or one in an `if`): what such a loop's
//! locals hold at the next pass depends on which way the last one ended, so
//! an index stored on one way only is not known.
//!
//! HOST-ONLY. No shader of glmark2's is here (GPL-3.0): `TERRAIN_LIGHTS` is
//! ours, in the shape of its terrain fragment shader's light loop.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_known_index
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::ir::{IoSlot, Node, Op};
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::sel::{Bank, SelDst};
use yakogl::shaderc::online::powervr::select::select;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_rt, SHC_BLEND_KEY_REPLACE, SHC_RT_F32};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// An R32F target: the pixel is the 32 bits of the colour's red.
const R32F: u32 = SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F32);

/// The light loop of terrain: one light, three arrays of one element, a
/// matrix read whole and an `if` on an element.
const TERRAIN_LIGHTS: &str = "#define LIGHTS 1\n\
    uniform vec3 color[LIGHTS];\nuniform vec3 position[LIGHTS];\nuniform float dist[LIGHTS];\nuniform mat4 view;\n";
const TERRAIN_BODY: &str = "vec3 sum = vec3(0.0);\n\
    for (int i = 0; i < LIGHTS; i++) {\n\
      vec4 p = view * vec4(position[i], 1.0);\n\
      vec3 l = p.xyz + v.xyz;\n\
      float d = 1.0;\n\
      if (dist[i] > 0.0) d = 3.0 - min(dot(l, l) * dist[i], 2.0);\n\
      sum += d * color[i] * max(dot(v.xyz, l), 0.0);\n\
    }\n\
    o = vec4(sum.x + 2.0 * sum.y + 4.0 * sum.z);";

/// `body` over the varying `v`, an array `u` of four, neighbours on both
/// sides of it that a read outside it must not reach, and the integer `n`.
fn shader(decl: &str, body: &str) -> String {
    format!(
        "#version 300 es\nprecision highp float;\nprecision highp int;\nin vec4 v;\n\
         uniform vec4 before;\nuniform float u[4];\nuniform vec4 after;\nuniform int n;\n{decl}\
         layout(location = 0) out vec4 o;\nvoid main() {{ {body} }}\n"
    )
}

/// Dword `k` of the uniform `name`: whole numbers, different per element.
fn uniform(name: &str, k: u32, n: i32) -> u32 {
    let x = match name {
        "n" => return n as u32,
        "u" => 1 + k,
        "before" | "after" => 100 + k,
        "dist" => 1,
        "color" => 2 + k,
        "position" => 1 + k,
        _ => (k * 7 + 3) % 5,
    };
    (x as f32).to_bits()
}

struct Ran {
    /// Indexed uniform reads selected, and in the module the front end made.
    indexed: usize,
    indexed_ir: usize,
    /// Per point, ours and the IR's pixel.
    pixels: Vec<(u32, u32)>,
}

/// Compile `src` and run it at each `(v, n)`, on the byte model and the IR.
fn run(src: &str, points: &[([f32; 4], i32)]) -> Ran {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let sel = select(&l.module, a).unwrap_or_else(|e| panic!("select: {e:?}\n{src}"));
        let indexed =
            sel.groups.iter().filter(|g| matches!(g.dst, Some(SelDst::Fixed { bank: Bank::Idx0, .. }))).count();
        let indexed_ir = l.module.instrs.iter().filter(|o| matches!(o, Op::LoadUniformIdx { .. })).count();
        let rec =
            compile_fragment_for(&l.module, &l.reflection, a, R32F).unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        // SAFETY: the record's code and uniform rows live in `keep`.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let name_of =
            |c: &[core::ffi::c_char]| c.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect::<String>();
        let mut pixels = Vec::new();
        for &(v, n) in points {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            inp.coeff[0] = 1.0f32.to_bits();
            for (c, x) in v.iter().enumerate() {
                inp.coeff[4 + 4 * c] = x.to_bits();
            }
            for u in rows {
                for k in 0..u.dwords as u32 {
                    inp.shared[u.dword_off as usize + k as usize] = uniform(&name_of(&u.name), k, n);
                }
            }
            let out = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}\n{src}"));
            let ir_in = usc_exec::ir::IrInputs {
                input: &|_, c| v[c as usize].to_bits(),
                uniform: &|d| {
                    let u = l.reflection.uniforms.iter().find(|u| (u.dword_off..u.dword_off + u.dwords).contains(&d));
                    u.map_or(0, |u| uniform(u.name, (d - u.dword_off) as u32, n))
                },
                marker: &|_| 0,
            };
            let want = usc_exec::ir::run_ir(&l.module, &ir_in).unwrap_or_else(|e| panic!("IR: {e}\n{src}"));
            assert!(!want.undefined, "{src}");
            let (_, lanes) = want.outputs.iter().find(|(s, _)| *s == IoSlot::FragColor(0)).expect("a colour");
            pixels.push((*out.get(&0).expect("pixel output 0"), lanes[0].expect("red stored").0));
        }
        Ran { indexed, indexed_ir, pixels }
    })
    .unwrap()
}

/// `v.x` from below to above every loop index here, `v.y` of both signs.
fn points() -> Vec<([f32; 4], i32)> {
    let mut p = Vec::new();
    for x in [-1.0f32, 0.5, 1.5, 2.5, 9.0] {
        for y in [-2.0f32, 3.0] {
            for n in [0, 2] {
                p.push(([x, y, 2.0, 1.0], n));
            }
        }
    }
    p
}

/// Ours is the IR's pixel at every point; the run, for what else is asked.
fn same(what: &str, src: &str, points: &[([f32; 4], i32)]) -> Ran {
    let r = run(src, points);
    for (p, (ours, ir)) in points.iter().zip(&r.pixels) {
        assert_eq!(ours, ir, "{what} at {p:?}: ours {}, the IR {}\n{src}", f32::from_bits(*ours), f32::from_bits(*ir));
    }
    r
}

#[test]
fn terrains_light_loop_reads_its_arrays_directly() {
    let r = same("terrain", &shader(TERRAIN_LIGHTS, TERRAIN_BODY), &points());
    assert!(r.indexed_ir >= 4, "the front end's reads are indexed: {}", r.indexed_ir);
    assert_eq!(r.indexed, 0, "an indexed read is left");
    assert!(r.pixels.iter().any(|p| p.0 != r.pixels[0].0), "the light shows");
}

/// Every element in turn, through several loops and arithmetic on the index.
#[test]
fn an_index_in_range_reads_its_element_directly() {
    for body in [
        "float s = 0.0; for (int i = 0; i < 4; i++) s = s * 8.0 + u[i]; o = vec4(s + v.x);",
        "float s = 0.0; for (int i = 3; i >= 0; i--) s = s * 8.0 + u[i]; o = vec4(s);",
        "float s = 0.0; for (int i = 0; i < 2; i++) for (int j = 0; j < 2; j++) s = s * 8.0 + u[2 * j + i]; o = vec4(s);",
        "float s = 0.0; for (float f = 0.0; f < 4.0; f += 1.0) s = s * 8.0 + u[int(f)]; o = vec4(s);",
        "float s = 0.0; for (int i = 0; i < 4; i++) { if (v.x > float(i)) s = s * 8.0 + u[i]; } o = vec4(s);",
    ] {
        assert_eq!(same(body, &shader("", body), &points()).indexed, 0, "{body}");
    }
}

/// Outside the array the read is the array's nearest end, as the indexed
/// read's clamp gives: below it, above it, and at the integers' ends.
#[test]
fn an_index_outside_the_array_reads_what_the_indexed_read_does() {
    for at in ["i - 2", "i + 2", "i - 1000000", "i + 1000000", "i + 2147483644", "i - 2147483647 - 1", "-i", "i * 3"] {
        /* the same index at run time: `n` is 0 at every point */
        let of = |z: &str| {
            shader("", &format!("float s = 0.0; for (int i = 0; i < 4; i++) s = s * 8.0 + u[({at}){z}]; o = vec4(s);"))
        };
        let p = [([1.0, 1.0, 1.0, 1.0], 0)];
        let (known, indexed) = (same(at, &of(""), &p), same(at, &of(" + n"), &p));
        assert_eq!(known.indexed, 0, "{at}");
        assert!(indexed.indexed > 0, "{at}: the index at run time");
        assert_eq!(known.pixels, indexed.pixels, "{at}");
    }
}

#[test]
fn an_index_at_run_time_stays_an_indexed_read() {
    for (body, reads) in [
        ("float s = 0.0; for (int i = 0; i < 2; i++) s = s * 8.0 + u[i + n]; o = vec4(s);", 2),
        ("float s = 0.0; for (int i = 0; i < 2; i++) s = s * 8.0 + u[int(v.x) + i]; o = vec4(s);", 2),
        /* stored in one arm of an `if` on data */
        ("int k = 0; for (int i = 0; i < 2; i++) { if (v.x > float(i)) k = i + 1; } o = vec4(u[k]);", 1),
        /* a loop kept as a loop: its index is a counter */
        ("float s = 0.0; for (int i = 0; i < n; i++) s = s * 8.0 + u[i]; o = vec4(s);", 1),
        ("float s = 0.0; for (int i = 0; i < 4; i++) { if (float(i) > v.x) break; s = s * 8.0 + u[i]; } o = vec4(s);", 1),
    ] {
        let p: Vec<_> = points().into_iter().chain([-3, 1, 7].map(|n| ([1.5, 0.0, 0.0, 0.0], n))).collect();
        assert_eq!(same(body, &shader("", body), &p).indexed, reads, "{body}");
    }
}

/// A loop inside makes the unroller expand the one that leaves on data.
const INNER: &str = "for (int j = 0; j < 2; j++) s += float(j);";

/// An index two ways into a pass store differently is not known in it.
#[test]
fn an_index_stored_beside_a_continue_on_data_is_the_runs_own() {
    for (what, body) in [
        ("the way that goes on stores it", "s = s * 8.0 + u[k]; INNER if (v.x > float(i)) continue; k = 2;"),
        ("both ways store it", "s = s * 8.0 + u[k]; INNER if (v.x > float(i)) { k = 1; continue; } k = 3;"),
        ("the continue is the other arm", "s = s * 8.0 + u[k]; INNER if (v.x < float(i)) k = 3; else { k = 1; continue; } s += 1.0;"),
        ("two of them", "s = s * 8.0 + u[k]; INNER if (v.x > float(i)) { k = 1; continue; } if (v.y > float(i)) { k = 2; continue; } k = 3;"),
        ("under an `if`", "s = s * 8.0 + u[k]; INNER if (v.y > 0.0) { if (v.x > float(i)) { k = 1; continue; } k = 2; }"),
        ("both arms continue", "s = s * 8.0 + u[k]; INNER if (v.x > float(i)) { k = 1; continue; } else { k = 2; continue; } "),
        ("an `if` on it", "INNER if (k == 2) s += 64.0; if (v.x > float(i)) { k = 1; continue; } k = 2;"),
        ("in the inner loop", "for (int j = 0; j < 2; j++) { s = s * 2.0 + u[k]; for (int l = 0; l < 2; l++) s += 1.0; if (v.x > float(j + i)) { k = 1; continue; } k = 3; }"),
    ] {
        let body = format!("float s = 0.0; int k = 0; for (int i = 0; i < 4; i++) {{ {} }} o = vec4(s * 8.0 + u[k]);", body.replace("INNER", INNER));
        same(what, &shader("", &body), &points());
        /* and in an arm of an `if` on data */
        let arm = body.replacen("for (int i", "if (v.z > 1.0) for (int i", 1);
        same(what, &shader("", &arm), &points());
    }
}

/// After a loop left on data, what the leaving pass stored counts.
#[test]
fn an_index_stored_beside_a_break_on_data_is_the_runs_own() {
    for body in [
        "INNER if (v.x < float(i)) { k = 1; break; }",
        "INNER if (v.x < float(i)) { k = 1; break; } k = 3;",
        "k = 2; INNER if (v.x < float(i)) { k = 1; break; } k = 2;",
        "INNER if (v.x < float(i)) { k = 1; break; } else { k = 2; break; }",
        "INNER if (v.x > float(i)) { k = 3; continue; } if (v.y > 0.0) { k = 1; break; } k = 2;",
    ] {
        let body = body.replace("INNER", INNER);
        /* one pass too: no later one stores what the leaving one did */
        for passes in [1, 4] {
            let src = format!(
                "float s = 0.0; int k = 0; for (int i = 0; i < {passes}; i++) {{ {body} }} o = vec4(s * 8.0 + u[k]);"
            );
            same(&body, &shader("", &src), &points());
        }
    }
}

/// How many passes a loop makes, when instances end a pass differently:
/// those a `continue` took on do not leave with the ones that `break`, and a
/// counter the two ways step differently has no one count. Expanded (the loop
/// inside) and kept as one loop.
#[test]
fn the_passes_of_a_loop_left_or_continued_on_data_are_the_runs_own() {
    for body in [
        "if (v.x > float(i)) continue; if (i == 2) break; s = s * 8.0 + u[i];",
        "if (v.x > float(i)) { s += 1.0; continue; } break;",
        "if (v.x > float(i)) { i++; continue; } s = s * 8.0 + u[i];",
        "if (v.x > float(i)) { s += 1.0; continue; } else { s += 2.0; continue; }",
        "if (v.x > float(i)) { s += 1.0; break; } else { s += 2.0; break; }",
    ] {
        for inner in ["", INNER] {
            let src = format!("float s = 0.0; for (int i = 0; i < 4; i++) {{ {inner} {body} }} o = vec4(s);");
            same(body, &shader("", &src), &points());
            let arm = src.replacen("for (int i", "if (v.z > 1.0) for (int i", 1);
            same(body, &shader("", &arm), &points());
        }
    }
}

/// The loop index itself stays known across a `continue` on data (both ways
/// step it), so the loop is expanded and its reads are direct.
#[test]
fn a_continue_on_data_leaves_the_loop_index_known() {
    let body = format!(
        "float s = 0.0; for (int i = 0; i < 4; i++) {{ {INNER} if (v.x > float(i)) continue; s = s * 8.0 + u[i]; }} o = vec4(s);"
    );
    let src = shader("", &body);
    assert_eq!(same("the loop index", &src, &points()).indexed, 0);
    store::with_scratch(|a| {
        use yakogl::shaderc::online::powervr::unroll::unroll;
        let text = a.alloc_str(&src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}", e.msg));
        let shared = unroll(&l.module, a).expect("expands").expect("loops").module;
        assert!(!shared.nodes.iter().any(|n| matches!(n, Node::Loop { .. })));
        let reads = shared.instrs.iter().filter(|o| matches!(o, Op::LoadUniformIdx { .. })).count();
        assert_eq!(reads, 4, "the rules the V3D uses keep every indexed read");
    })
    .unwrap();
}
