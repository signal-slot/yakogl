// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-powervr,shaderc-online
//!
//! The PowerVR online compiler on gl_test case 262's L-arm vertex shader
//! (`driver/tools/pvrlab/gl_test_vsfscost.inc`, the map line shader's
//! stand-in), in instruction groups, the method of
//! `tests/pvr_line_vs_cost.rs` (issue #31114).
//!
//! The shader divides and takes the remainder of signed and unsigned
//! integers by constants: `/ 256`, `% 256`, `/ -256`, `/ 3`, `% 3`, `/ 1`.
//! A constant divisor takes the forms every GPU shares
//! (`shaderc::online::idiv_const`) in place of the general divide. The
//! shader is read from the case's own file and built as `vfc_make_vs`
//! builds it, with 0, 1, 3 and 7 varyings. HOST-ONLY; static counts.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vsfscost_line_div
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online", not(feature = "report-es2")))]

use std::ffi::{c_char, CStr, CString};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::SHC_ONLINE;
use yakogl::shaderc::{ShcShader, SHC_STAGE_VERTEX};

/// The case's file, from the repository's root.
const INC: &str = include_str!("../driver/tools/pvrlab/gl_test_vsfscost.inc");

/// The groups of the L arm by varyings (0, 1, 3, 7). It was 284, 290, 298
/// and 317 with every signed or non-power-of-two constant divisor the
/// general divide (issue #31114's count), and 218, 224, 232 and 251 until an
/// output's components were placed in consecutive registers (issue #1199). A
/// change that moves one moves it here, with its reason in the commit.
const GROUPS: [(u32, usize); 4] = [(0, 215), (1, 220), (3, 226), (7, 240)];

/// The C string literals of `static const char <name>[] = ...;` in [`INC`],
/// joined and unescaped.
fn c_literal(name: &str) -> String {
    let head = format!("static const char {name}[] =");
    let at = INC.find(&head).unwrap_or_else(|| panic!("{name} is not in the case's file")) + head.len();
    let end = at + INC[at..].find(";\n").expect("the literal's end");
    let mut out = String::new();
    let mut chars = INC[at..end].chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        loop {
            match chars.next().expect("an open literal") {
                '"' => break,
                '\\' => match chars.next().expect("an escape") {
                    'n' => out.push('\n'),
                    e @ ('"' | '\\') => out.push(e),
                    e => panic!("an escape this reader does not know: \\{e}"),
                },
                ch => out.push(ch),
            }
        }
    }
    out
}

/// `vfc_make_vs(VFC_VS_L, rows)`. The fixed lines are checked against the
/// file, so a change of the case's text shows here.
fn line_vs(rows: u32) -> String {
    const HEAD: &str = "#version 300 es\\nprecision highp float;\\nuniform mat4 u_m;\\nuniform float u_z;\\n\"\n\t\t\t    \"uniform vec4 u_a;\\nin vec2 a_xy;\\nin ivec2 a_aux;\\n";
    const ROW_DECL: &str = "\"%s vec4 v%u;\\n\"";
    const ROW: &str = "\"    v%u = a + vec4(%u.0, a_xy, 1.0);\\n\"";
    const TAIL: &str = "\"    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\\n}\\n\"";
    for t in [HEAD, ROW_DECL, ROW, TAIL] {
        assert!(INC.contains(t), "vfc_make_vs no longer has {t:?}");
    }
    let mut s = String::from(
        "#version 300 es\nprecision highp float;\nuniform mat4 u_m;\nuniform float u_z;\nuniform vec4 u_a;\nin vec2 \
         a_xy;\nin ivec2 a_aux;\n",
    );
    for r in 0..rows {
        s += &format!("out vec4 v{r};\n");
    }
    s += &c_literal("vfc_line_body");
    s += "void main() {\n";
    s += &c_literal("vfc_line_main");
    for r in 0..rows {
        s += &format!("    v{r} = a + vec4({r}.0, a_xy, 1.0);\n");
    }
    s += "    gl_Position = u_m * vec4(a_xy, 0.0, 1.0) + u_z * a;\n}\n";
    s
}

fn compile(src: &str) -> ShcShader {
    let text = CString::new(src).unwrap();
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 512];
    // SAFETY: the online back end's entry; valid source, output and log.
    let rc =
        unsafe { SHC_ONLINE.compile.unwrap()(SHC_STAGE_VERTEX, text.as_ptr(), &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the log is NUL-terminated by the entry.
    assert_eq!(rc, 0, "{:?}", unsafe { CStr::from_ptr(log.as_ptr()) });
    out
}

fn groups(sh: &ShcShader) -> usize {
    let image: Vec<u8> = sh.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
    for_each_group(&image, |_, _| Ok(())).unwrap()
}

/// The L arm's divisions are in the text this test compiles.
#[test]
fn the_l_arm_divides_by_the_constants_of_the_issue() {
    let s = line_vs(0);
    for d in ["/ 256;", "/ 256)", "/ -256)", "/ 256u)", "% 256u)", "% 256)", "/ 3)", "% 3)", "/ 1)"] {
        assert!(s.contains(d), "{d:?} is not in the L arm:\n{s}");
    }
}

/// The groups of the L arm are pinned ([`GROUPS`]).
#[test]
fn the_l_arm_s_groups() {
    let got: Vec<(u32, usize)> = GROUPS.iter().map(|&(rows, _)| (rows, groups(&compile(&line_vs(rows))))).collect();
    assert_eq!(got, GROUPS);
}
