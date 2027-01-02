// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An expression of any length or depth is compiled or refused, on a thread
//! of 256 KiB: it never ends the process (issue #35316).
//!
//! `a + b + c + ...` nests to the left without a limit, so no walk over an
//! expression calls itself for the left operand of a binary operator
//! (`ast::Ast::spine`). Everything else that nests -- parentheses, calls,
//! unary operators, swizzles -- is bounded by the parser
//! (`parser::MAX_NEST`) with a compile error.
//!
//! The front end alone is shared by every GPU; the back end after it is this
//! build's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test expression_depth
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test expression_depth
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test expression_depth
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test expression_depth
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(feature = "shaderc-online")]
use core::ffi::c_char;
use yakogl::shaderc::online::{arena::Arena, backend, lower::compile_to_ir, sema::Stage};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT};

/// The smallest stack a product gives a thread that compiles.
const STACK: usize = 256 << 10;

/// One whole compile at a time: the compiler's keep arena is the process's.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

const TOO_DEEP: &str = "nested too deeply";

/// The stack of [`a_long_sum_of_samples_takes_no_stack`].
const TIGHT: usize = 192 << 10;

/// `f` on a thread of `stack` bytes: an overflow ends the test process.
fn on_a_small_stack<R: Send + 'static>(stack: usize, f: impl FnOnce() -> R + Send + 'static) -> R {
    std::thread::Builder::new().stack_size(stack).spawn(f).expect("a thread").join().expect("no panic")
}

/// A fragment shader whose colour is the float expression `e`.
fn shader(e: &str) -> String {
    format!(
        "precision highp float; uniform float a; uniform float b; uniform vec4 v; uniform mat2 m;\n\
         uniform sampler2D s; varying vec2 t;\n\
         float f(float x) {{ return x * b; }}\n\
         void main() {{ float n = a; float k = b; bool q = a < b; gl_FragColor = vec4({e}); }}"
    )
}

/// The front end's verdict of `e`, in an arena no expression here fills.
fn front(e: String) -> Result<(), String> {
    on_a_small_stack(STACK, move || {
        let src = shader(&e);
        let mut buf = vec![0u8; 256 << 20];
        let a = Arena::new(&mut buf);
        compile_to_ir(&a, Stage::Fragment, &src).map(|_| ()).map_err(|e| e.msg.to_string())
    })
}

/// This build's verdict of `e`, on a thread of `stack` bytes.
fn whole(stack: usize, e: String) -> Result<(), String> {
    whole_source(stack, shader(&e))
}

/// [`whole`] of the fragment shader `src`.
fn whole_source(stack: usize, src: String) -> Result<(), String> {
    on_a_small_stack(stack, move || {
        let src = src + "\0";
        let _one = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
        backend::forget_compiled();
        let mut sh = ShcShader::ZERO;
        let mut log = [0 as c_char; 1024];
        let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
        // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
        let rc = unsafe { compile(SHC_STAGE_FRAGMENT, src.as_ptr().cast(), &mut sh, log.as_mut_ptr(), log.len()) };
        if rc == 0 {
            return Ok(());
        }
        Err(log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect())
    })
}

/// `first` and `n` times `next`: a chain down the left side.
fn chain(first: &str, next: &str, n: usize) -> String {
    format!("{first}{}", next.repeat(n))
}

/// `n` times `open`, `inner`, `n` times `close`.
fn nested(open: &str, inner: &str, close: &str, n: usize) -> String {
    format!("{}{inner}{}", open.repeat(n), close.repeat(n))
}

/// Chains of `n` operators in every form an operator is lowered.
fn chains(n: usize) -> Vec<String> {
    vec![
        chain("a", " + b", n),
        chain("a", " * b", n),
        chain("a", " - b * a", n),
        chain("1.0", " + 1.0", n),
        format!("({}).x", chain("v", " * v.yzwx + v", n)),
        format!("float({})", chain("q", " || a < b", n)),
        format!("float({})", chain("q", " == q", n)),
        /* a slot before the left operand */
        format!("float({})", chain("q", " && (n = k) < b", n)),
        format!("float({})", chain("q", " || f(a) < b", n)),
        format!("float({})", chain("q", " && f(a) < b == q || q", n)),
        format!("({}).x", chain("v.xy", " * m", n)),
        format!("({}).x", chain("v.xy", " * m + v.zw", n)),
        format!("({})[0].x", chain("m", " + m * a", n)),
        format!("({})[0].x", chain("m", " * a", n)),
        format!("({} > 0.0 ? a : b)", chain("1.0", " + 1.0", n)),
    ]
}

/// Sum and product of `n + 1` samples, whose reassociation the Mali back
/// end asks about.
fn samples(n: usize) -> [String; 2] {
    ["+", "*"].map(|op| chain("texture2D(s, t)", &format!(" {op} texture2D(s, t)"), n))
}

/// What nests otherwise, `n` deep.
fn nests(n: usize) -> Vec<String> {
    vec![
        nested("(a + ", "b", ")", n),
        nested("a * (b + ", "b", ")", n),
        nested("max(a, ", "b", ")", n),
        nested("max(", "b", ", a)", n),
        nested("f(", "a", ")", n),
        nested("vec4(", "a", ").x", n),
        nested("- ", "a", "", n),
        nested("(a < b ? a : ", "b", ")", n),
        nested("(n = ", "b", ")", n),
        chain("v", ".xyzw", n) + ".x",
        chain("(a", ", b", n) + ")",
        nested("(m * ", "v.xy", ")", n) + ".x",
        nested("(v * ", "m[0].xyxy", ")", n) + ".x",
        format!("({})[0].x", nested("(a * ", "m", ")", n)),
    ]
}

/// No chain is too long for the front end.
#[test]
fn a_chain_of_operators_takes_no_stack() {
    for n in [100, 1023, 5000] {
        for e in chains(n) {
            let what = e[..e.len().min(40)].to_string();
            assert_eq!(front(e), Ok(()), "{n} times: {what}");
        }
    }
}

/// What nests is compiled up to a depth and refused from there on.
#[test]
fn an_expression_nests_to_a_bound() {
    for n in [1, 20, 40, 60, 100, 1000, 20_000] {
        for e in nests(n) {
            let what = e[..e.len().min(40)].to_string();
            match front(e) {
                Ok(()) => assert!(n < 100, "{n} deep, compiled: {what}"),
                Err(m) => assert!(n > 20 && m == TOO_DEEP, "{n} deep, refused as {m:?}: {what}"),
            }
        }
    }
}

/// A chain of matrix products lowers its left side once per column, so in
/// between it is a question of the arena.
#[test]
fn a_chain_of_matrix_products_nests_too() {
    let e = |n| format!("({})[0].x", chain("m", " * m", n));
    assert_eq!(front(e(4)), Ok(()));
    for n in [100, 20_000] {
        assert_eq!(front(e(n)), Err(TOO_DEEP.to_string()), "{n} products");
    }
}

/// The whole compile: a program, or the refusal of a limit of the back end.
#[test]
fn a_long_expression_does_not_end_the_process() {
    for n in [20, 40, 60, 100, 1023] {
        for e in chains(n).into_iter().chain(nests(n)) {
            let what = e[..e.len().min(40)].to_string();
            let r = whole(STACK, e);
            println!("{n} {what}: {r:?}");
        }
    }
}

/// A chain as the argument before one that writes what the chain reads, and
/// as the index of an element whose new value writes it:
/// `argument_is_early` (lower/index_order.rs) walks it, in the Mali build
/// alone, whose shader NIR path has the origin table. As `place_reads` was
/// without its loop, 2,000 operators ended the process there.
#[test]
fn a_chain_in_an_argument_read_early_takes_no_stack() {
    for n in [20, 2000, 5000, 20000] {
        for op in ["+", "-", "*"] {
            for stmt in [
                "r = g(E, h());",
                "r = gs(S(E, a), h());",
                "r = g(E + G, h() + E);",
                "e[int(E)] = h();",
                "e[int(G)] = h() + E;",
            ] {
                let e = chain("G", &format!(" {op} a"), n);
                let stmt = stmt.replace('E', &e);
                let src = format!(
                    "precision highp float; uniform float a; float G; struct S {{ float x; float y; }};\n\
                     float h() {{ G = 1.0; return a; }}\n\
                     float g(float x, float y) {{ return x * y; }}\n\
                     float gs(S s, float y) {{ return s.x * y + s.y; }}\n\
                     void main() {{ float r = 0.0; float e[2]; e[0] = a; e[1] = a; G = a;\n\
                     {stmt}\n\
                     gl_FragColor = vec4(r + e[0] + e[1]); }}"
                );
                let r = whole_source(STACK, src);
                println!("{n} {op}: {r:?}");
            }
        }
    }
}

/// The matrix functions of GLSL ES 3.00 in one another, in one expression
/// and through a chain of functions that each nest the one before: a program
/// or a refusal, the front end's or a limit of the back end.
#[test]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses
fn nested_matrix_functions_do_not_end_the_process() {
    for (open, close) in [("transpose(", ")"), ("inverse(", ")"), ("inverse(m * transpose(", "))")] {
        for n in [1, 5, 20, 40, 60, 64, 70, 80, 90] {
            for calls in [0, 15] {
                let mut src = String::from(
                    "#version 300 es\nprecision highp float; uniform mat3 m; uniform vec3 v; out vec4 o;\n",
                );
                for f in 0..calls {
                    let inner = if f == 0 { "x".to_string() } else { format!("f{}(x)", f - 1) };
                    src += &format!("mat3 f{f}(mat3 x) {{ return {}; }}\n", nested(open, &inner, close, n));
                }
                let e = if calls == 0 { nested(open, "m", close, n) } else { format!("f{}(m)", calls - 1) };
                let r = whole_source(STACK, format!("{src}void main() {{ o = vec4({e} * v, 1.0); }}"));
                println!("{n} {open} in {calls} functions: {r:?}");
                assert!(n < 90 || r.is_err(), "{n} {open} in {calls} functions");
            }
        }
    }
}

/// A walk that calls itself once a link of the chain must show here whatever
/// size the compiler gives its frame, so the chain is near the longest the
/// back end takes that far (1,800 links; from 1,900 it is refused earlier)
/// and the stack is under [`STACK`]: `glsl::Tree::chain` without its bound
/// takes 460 KiB with rustc 1.99.1, and about 250 KiB at the 96 bytes a link
/// of 1.101.0.
#[test]
fn a_long_sum_of_samples_takes_no_stack() {
    for n in [1023, 1800] {
        for e in samples(n) {
            let r = whole(TIGHT, e);
            println!("{n} samples: {r:?}");
        }
    }
}
