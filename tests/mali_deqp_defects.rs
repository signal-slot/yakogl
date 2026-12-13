// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_defects_*` (plan #387, item
//! defects-ref: the two back end defects of section 18.4 of
//! `docs/notes/mali-deqp-families.md` other than `Defect(IrIndex)`; see
//! `docs/notes/mali-deqp-defects.md`). One test per reference:
//!
//! - defect `encode`, `MaliError::Defect(Encode)` on a vertex shader that
//!   reads more than 16 attributes (`pack.rs` `Fill::done`: `LD_ATTR_IMM`'s
//!   4-bit `attribute_index` takes record 16):
//!   `encode_max_cond_float`
//!   (`attribute_location.bind_aliasing.max_cond_float`, 32 attributes on 16
//!   locations) and `encode_reduced` (18 on 9). Mesa draws them with the
//!   aliasing bindings of each reference's `.bind` file, so these two are
//!   compiled the way glLinkProgram compiles them after glBindAttribLocation
//!   ([`compile_bound`]: the attribute relink with the program's map), not by
//!   `mali_ref::compile_pair`;
//! - defect `lanecycle`, in the fragment compile `nir_fs::lane_tree` and
//!   `nir_fs::vectorise` call each other without end on a pair whose second
//!   lane is a constant (a stack overflow until `nir_fs::pair_node` refused
//!   the pair asked for again as `Defect(LaneCycle)`): `lanecycle_fs`
//!   (`shaders.random.scalar_conversion.fragment.96`, the fragment shader of
//!   `.combined.96` too) and `lanecycle_reduced`
//!   (`vec4(2.0) * b * vec4(0.0, 0.0, b, 0.0)`);
//! - defect `widelane` (plan #326, item fix-widelane-defect), a
//!   `Defect(IrIndex)` in `nir_fs::operand`: `widelane_uniftype_float`
//!   (`state_query.shader.program_active_uniform_types`, its `float`
//!   section), byte-equal since the fix.
//!
//! The `encode` and `lanecycle` references are not byte-equal at the tip:
//! each of those tests is ignored with its outcome quoted. The `lanecycle`
//! ones are refused by name ([`PINNED`], [`OPERAND`]): the cycle is gone
//! (plan #402 fix-irindex), and since plan #336's bx49-fold-fix the walk
//! keeps lane w's `(2.0 * b) * 0.0` a product as Mesa does (the walk had
//! folded it to 0.0, a wrong value beside Mesa's -0.0 or NaN) and does not
//! lower that lane. The lowering removes the `ignore` and the entry in
//! `PINNED` or `DIFFERS` together.
//! `defects_pinned` runs now: it asserts each pinned reference's refusal,
//! that each of `DIFFERS` compiles and differs, and names every one that
//! moved.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_defects
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use core::ffi::c_char;
use std::sync::Mutex;
use yakogl::shaderc::online::mali::MaliShader;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{
    ShcAttribBinding, ShcAttribMap, ShcShader, SHC_MAX_DECLARED_ATTRIBS, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX,
};

const LOG: usize = 4096;
/// `GL_FLOAT`: every attribute of the `encode` references is a float.
const GL_FLOAT: u16 = 0x1406;

#[test]
#[ignore = "differs: the mediump vertex arithmetic is fp32 here, fp16 in Mesa (#4536)"]
fn defects_encode_max_cond_float() {
    assert_matches_bound("deqp_defects_encode_max_cond_float");
}

#[test]
#[ignore = "differs: the mediump vertex arithmetic is fp32 here, fp16 in Mesa (#4536)"]
fn defects_encode_reduced() {
    assert_matches_bound("deqp_defects_encode_reduced");
}

#[test]
#[ignore = "refused: lane w's kept (2.0 * b) * 0.0 is not lowered (OPERAND); pinned by defects_pinned"]
fn defects_lanecycle_fs() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("deqp_defects_lanecycle_fs");
}

#[test]
#[ignore = "refused: lane w's kept (2.0 * b) * 0.0 is not lowered (OPERAND); pinned by defects_pinned"]
fn defects_lanecycle_reduced() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("deqp_defects_lanecycle_reduced");
}

/// defect `widelane`, `Defect(IrIndex)` in the fragment compile
/// (`nir_fs::operand`): a colour of one fp32 uniform word in every lane
/// (`state_query.shader.program_active_uniform_types`'s `float` section,
/// `vec4(uniformValue)` of a `uniform highp float`), its narrowing
/// (`Leaf::WideLane` in nir_fs.rs) read at the store but never made.
#[test]
fn defects_widelane_uniftype_float() {
    let _one = one_at_a_time();
    mali_ref::assert_matches("deqp_defects_widelane_uniftype_float");
}

/// The `encode` pairs compiled without their bindings: the vertex shader's
/// code waits for the link's locations (#11388; it was `Defect(Encode)`).
const ENCODE: &str = "a vertex shader whose active attributes take more than 16 locations, without the link's \
                      locations (glBindAttribLocation), is not lowered yet";

/// The `lanecycle` pair's refusal (it was `Defect(LaneCycle)`, then
/// compiled with lane w folded to 0.0): Mesa keeps `2b * 0.0` a product of
/// the pair (`U16_TO_U32 r0, r0^.h0`, then one `FMA.v2f16`), the walk keeps
/// the product (nir_fs.rs `const_product` folds no product by ±0.0) and
/// refuses it by name.
const OPERAND: &str = "a fragment shader operand of a form or in a place no reference draws";

/// Every refused reference and the refusal its program's compile gives now
/// (the `encode` ones: the program's vertex shader with no bindings; with
/// their bindings they compile and differ, see their tests).
const PINNED: &[(&str, &str)] = &[
    ("deqp_defects_encode_max_cond_float", ENCODE),
    ("deqp_defects_encode_reduced", ENCODE),
    ("deqp_defects_lanecycle_fs", OPERAND),
    ("deqp_defects_lanecycle_reduced", OPERAND),
];

/// The references that compile with other words than Mesa's: none since
/// the `lanecycle` pair is refused ([`OPERAND`]).
const DIFFERS: &[&str] = &[];

/// The references that compile byte-equal (their tests run).
const MATCHED: &[&str] = &["deqp_defects_widelane_uniftype_float"];

#[test]
fn defects_pinned() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.starts_with("deqp_defects_"))
        /* the `deqp_defects_irindex_*` references are tests/mali_deqp_irdefect.rs's */
        .filter(|f| !f.starts_with("deqp_defects_irindex_"))
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut named: Vec<&str> =
        PINNED.iter().map(|(n, _)| *n).chain(MATCHED.iter().copied()).chain(DIFFERS.iter().copied()).collect();
    named.sort();
    assert_eq!(on_disk, named, "a deqp_defects_* reference is neither pinned nor matched here");
    let mut moved: Vec<String> = PINNED
        .iter()
        .filter_map(|(name, text)| {
            let _one = one_at_a_time();
            mali_ref::refusal_change(name, text)
        })
        .collect();
    for name in DIFFERS {
        let _one = one_at_a_time();
        let r = mali_ref::Reference::load(name);
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) if mali_ref::differences(&r, &pair).is_empty() => {
                moved.push(format!("{name}: now byte-equal; move it to MATCHED"))
            }
            Ok(_) => {}
            Err(e) => moved.push(format!("{name}: now refused: {e}")),
        }
    }
    assert!(moved.is_empty(), "{}", moved.join("\n"));
}

/* ---- the program as glBindAttribLocation and glLinkProgram build it ---- */

/// The compiler's process-wide state takes one pair at a time
/// (`mali_ref::compile_pair` holds its own lock; this one covers
/// [`compile_bound`], the pin's calls and the `lanecycle` tests, so every
/// test of this binary compiles and reads under the one lock that
/// tools/source_rules.py (its rule `compiler-reset`)
/// asks for: `forget_compiled` resets the arena all of them read).
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

fn log_text(log: &[c_char]) -> String {
    let s: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    s.trim().replace('\n', " / ")
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    let z = format!("{src}\0");
    let f = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, z.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(log_text(&log))
    }
}

/// The `.bind` file of a reference: (name, location) per line, `#` lines
/// left out; two names at one location alias.
fn bindings(name: &str) -> Vec<(String, u8)> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/mali/testdata/{name}.bind"));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut w = l.split_whitespace();
            let n = w.next().expect("a name").to_string();
            let loc = w.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("{name}.bind: {l}"));
            (n, loc)
        })
        .collect()
}

/// The map `src/gl/program.rs` (`attrib_layout`) builds for these bindings:
/// every declared attribute bound, read, one float column each.
fn attrib_map(binds: &[(String, u8)]) -> ShcAttribMap {
    assert!(binds.len() <= SHC_MAX_DECLARED_ATTRIBS);
    let mut map = ShcAttribMap::ZERO;
    for (d, (n, loc)) in map.b.iter_mut().zip(binds) {
        let mut name = [0 as c_char; 32];
        for (c, b) in name.iter_mut().zip(n.bytes()) {
            *c = b as c_char;
        }
        *d = ShcAttribBinding { name, location: *loc, columns: 1, gl_type: GL_FLOAT, active: 1 };
    }
    map.count = binds.len() as u8;
    map
}

fn stage_of(sh: &ShcShader) -> mali_ref::Stage {
    let code = sh.usc_words().chunks(2).map(|c| c[0] as u64 | (c[1] as u64) << 32).collect();
    let uniforms = if sh.uniforms.is_null() {
        Vec::new()
    } else {
        // SAFETY: the rows live in the record's keep memory, as long as `sh`.
        let rows = unsafe { core::slice::from_raw_parts(sh.uniforms, sh.num_uniforms as usize) };
        rows.iter()
            .map(|u| {
                let b: Vec<u8> = u.name.iter().map(|&b| b as u8).take_while(|&b| b != 0).collect();
                (String::from_utf8_lossy(&b).into_owned(), u.dword_off, u.dwords, u.gl_type)
            })
            .collect()
    };
    let m = MaliShader::of(sh).expect("a Mali record");
    mali_ref::Stage {
        code,
        work_reg_count: m.work_reg_count,
        preload: m.preload,
        secondary: m.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: m.no_psiz_offset,
        fau: m.fau.to_vec(),
        uniforms,
    }
}

/// The pair as the GL core builds it with aliasing bindings
/// (`src/gl/program.rs`): both shaders compile (glCompileShader), the
/// vertex shader is compiled again with the program's attribute map and the
/// fragment shader (`compile_vs_linked`, `link_attrib_layout`), then the
/// link. Err is the first failure's log.
fn compile_bound(vs_src: &str, fs_src: &str, binds: &[(String, u8)]) -> Result<mali_ref::Pair, String> {
    let _one = one_at_a_time();
    yakogl::shaderc::online::backend::forget_compiled();
    compile(SHC_STAGE_VERTEX, vs_src)?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, fs_src)?;
    let map = attrib_map(binds);
    let relink = SHC_ONLINE.compile_vs_linked.expect("the online back end relinks");
    let vs_z = format!("{vs_src}\0");
    let mut vs = ShcShader::ZERO;
    let mut log = [0 as c_char; LOG];
    // SAFETY: a NUL-terminated source, a map and a fragment shader that live
    // across the call, a real output and a log of the size announced.
    let rc = unsafe { relink(vs_z.as_ptr() as *const c_char, &map, &fs, &mut vs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    let link = SHC_ONLINE.link.expect("the online back end links");
    // SAFETY: two distinct valid shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc != 0 {
        return Err(log_text(&log));
    }
    Ok(mali_ref::Pair { vs: stage_of(&vs), fs: stage_of(&fs) })
}

fn assert_matches_bound(name: &str) {
    let r = mali_ref::Reference::load(name);
    let pair = compile_bound(&r.vs, &r.fs, &bindings(name)).unwrap_or_else(|e| panic!("{name}: refused: {e}"));
    let d = mali_ref::differences(&r, &pair);
    assert!(d.is_empty(), "{name}: differs from its reference:\n{}", d.join("\n"));
}
