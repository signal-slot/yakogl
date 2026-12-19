// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): what dEQP-GLES3's `shaders.random` and
//! `uniform_api.random` programs, and the `shaders.texture_functions` ones,
//! still ask of the online compiler once the look-up families have landed
//! (`select/tex_{shadow,grad,proj,offset}.rs`, dispatched by
//! `select/tex_es3.rs`).
//!
//! The family tests (tests/es3_shadow_gc.rs, es3_texfn_grad_gc.rs,
//! es3_texfn_proj_gc.rs, es3_texfn_offset_gc.rs) build each form from
//! dEQP's templates. This one compiles the programs dEQP itself writes,
//! verbatim: `tests/fixtures/es3_texfn_random_gc_programs.txt` holds every
//! program of `shaders.texture_functions` (but the `invalid.*` negative
//! cases, whose refusal is the front end's and is what dEQP expects),
//! `shaders.random.texture`, `shaders.random.all_features`, and
//! `uniform_api.random.21` and `.83`, as a host run of VK-GL-CTS 93bca01
//! logged them (`tools/cts/host-deqp-run.sh --gpu=vivante --module=gles3`,
//! with `--deqp-log-shader-sources=enable`, the programs taken out by
//! `tools/cts/deqp-es2-programs.py`). The random generator's text is the
//! boards' (the host dEQP build takes `tools/cts/host-fma-flags.sh`). The
//! file's first lines are `@@ program <case> <vertex> <fragment> <expect>`,
//! one per distinct program (the first case that uses it); then each
//! distinct stage text once, after `@@ stage <id>`.
//!
//! Each program is compiled stage by stage and linked through `SHC_ONLINE`,
//! the path glCompileShader and glLinkProgram take. `compiles` must link.
//! `refused` is the one GC refusal left in these groups, and it is not a
//! look-up: `textureSize(s, u_lod)` at a level that is not a literal 0
//! (`shaders.texture_functions.texturesize.*`; `Sel::tex_size` in
//! `online/select.rs` takes level 0 only). It must still be refused by that
//! name, so that the change which selects it also moves these rows.
//!
//! HOST-ONLY: compile and link outcomes; never the GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_texfn_random_gc
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_char;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use yakogl::shaderc::online::backend::forget_compiled;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

const PROGRAMS: &str = include_str!("fixtures/es3_texfn_random_gc_programs.txt");

/// The refusal the `texturesize` programs still get, by name.
const TEX_SIZE_LEVEL_REFUSED: &str = "textureSize at a level other than a literal 0 is not selected yet";

/// The compiler keeps its output in one arena that every compile resets:
/// one program at a time.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static COMPILING: Mutex<()> = Mutex::new(());
    COMPILING.lock().unwrap_or_else(|p| p.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Expect {
    Compiles,
    Refused,
}

struct Program {
    case: &'static str,
    vs: &'static str,
    fs: &'static str,
    expect: Expect,
}

/// The fixture's programs, each with its two stage texts.
fn programs() -> Vec<Program> {
    let mut stages: BTreeMap<&str, &str> = BTreeMap::new();
    let mut rows = Vec::new();
    let mut rest = PROGRAMS;
    while let Some(line_end) = rest.find('\n') {
        let line = &rest[..line_end];
        if let Some(r) = line.strip_prefix("@@ program ") {
            let f: Vec<&str> = r.split(' ').collect();
            assert_eq!(f.len(), 4, "a program row: {line}");
            let expect = match f[3] {
                "compiles" => Expect::Compiles,
                "refused" => Expect::Refused,
                e => panic!("unknown expectation {e} in {line}"),
            };
            rows.push((f[0], f[1], f[2], expect));
            rest = &rest[line_end + 1..];
        } else if let Some(id) = line.strip_prefix("@@ stage ") {
            let body = &rest[line_end + 1..];
            let end = body.find("\n@@ stage ").map_or(body.len(), |e| e + 1);
            assert!(stages.insert(id, &body[..end]).is_none(), "stage {id} twice");
            rest = &body[end..];
        } else {
            panic!("a fixture line outside any block: {line}");
        }
    }
    assert!(rest.is_empty(), "the fixture ends inside a line");
    rows.into_iter()
        .map(|(case, v, f, expect)| Program {
            case,
            vs: stages.get(v).unwrap_or_else(|| panic!("{case}: no stage {v}")),
            fs: stages.get(f).unwrap_or_else(|| panic!("{case}: no stage {f}")),
            expect,
        })
        .collect()
}

fn text_of(log: &[c_char]) -> String {
    log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn compile(stage: u32, src: &str) -> Result<ShcShader, String> {
    let text = std::ffi::CString::new(src).expect("no NUL in a shader");
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let compile = SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(out)
    } else {
        Err(text_of(&log))
    }
}

/// glCompileShader on both stages, then glLinkProgram: `Ok` when linked,
/// else the stage and its log.
fn build(p: &Program) -> Result<(), String> {
    let _serial = one_at_a_time();
    forget_compiled();
    let vs = compile(SHC_STAGE_VERTEX, p.vs).map_err(|m| format!("vertex: {m}"))?;
    let mut fs = compile(SHC_STAGE_FRAGMENT, p.fs).map_err(|m| format!("fragment: {m}"))?;
    let link = SHC_ONLINE.link.expect("the online back end links");
    let mut log = [0 as c_char; 1024];
    // SAFETY: two distinct compiled shaders and a log of the size announced.
    let rc = unsafe { link(&vs, &mut fs, log.as_mut_ptr(), log.len()) };
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("link: {}", text_of(&log)))
    }
}

/// Build every program of the group whose case names start with `group`;
/// every one that does not come out as its row says is listed.
fn check(group: &str) {
    let all: Vec<Program> = programs().into_iter().filter(|p| p.case.starts_with(group)).collect();
    assert!(!all.is_empty(), "no program of {group} in the fixture");
    let mut wrong = Vec::new();
    for p in &all {
        match (p.expect, build(p)) {
            (Expect::Compiles, Ok(())) => {}
            (Expect::Compiles, Err(e)) => wrong.push(format!("{}: refused: {e}", p.case)),
            (Expect::Refused, Ok(())) => wrong.push(format!(
                "{}: now builds; it was refused with \"{TEX_SIZE_LEVEL_REFUSED}\": make its row `compiles`",
                p.case
            )),
            (Expect::Refused, Err(e)) if e.contains(TEX_SIZE_LEVEL_REFUSED) => {}
            (Expect::Refused, Err(e)) => wrong.push(format!("{}: refused with another reason: {e}", p.case)),
        }
    }
    assert!(wrong.is_empty(), "{} of {} {group} program(s):\n{}", wrong.len(), all.len(), wrong.join("\n"));
}

#[test]
fn random_texture_programs_build() {
    check("shaders.random.texture.");
}

#[test]
fn random_all_features_programs_build() {
    check("shaders.random.all_features.");
}

#[test]
fn uniform_api_random_21_and_83_build() {
    check("uniform_api.random.");
}

#[test]
fn texture_functions_programs_build() {
    check("shaders.texture_functions.");
}

/// The one refusal left is `textureSize` at a run-time level, and it is
/// only that: every refused row is a `texturesize` case, and every
/// look-up group of `shaders.texture_functions` is in the fixture with all
/// its rows `compiles`.
#[test]
fn the_only_refusal_left_is_texture_size_at_a_level() {
    let all = programs();
    for p in all.iter().filter(|p| p.expect == Expect::Refused) {
        assert!(p.case.starts_with("shaders.texture_functions.texturesize."), "{}", p.case);
    }
    for group in [
        "texture.",
        "textureoffset.",
        "textureproj.",
        "textureprojoffset.",
        "texturelod.",
        "texturelodoffset.",
        "textureprojlod.",
        "textureprojlodoffset.",
        "texturegrad.",
        "texturegradoffset.",
        "textureprojgrad.",
        "textureprojgradoffset.",
        "texelfetch.",
        "texelfetchoffset.",
    ] {
        let name = format!("shaders.texture_functions.{group}");
        let rows: Vec<&Program> = all.iter().filter(|p| p.case.starts_with(&name)).collect();
        assert!(!rows.is_empty(), "no {name} program in the fixture");
        assert!(rows.iter().all(|p| p.expect == Expect::Compiles), "{name} has a refused row");
    }
}
