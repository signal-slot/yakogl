// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A constant expression with a matrix constructor in it, wherever it
//! stands: GLSL folds it, so the constructor has no temporary of its own.
//! The list is pull request #35243's (issue #34284). Each program is taken
//! on arch 7 and arch 10, at highp and mediump, its expression in the
//! vertex shader and in the fragment shader. Mesa's words for some of the
//! forms are tools/mali/testdata/v7/constmat (plain_programs.rs).

use yakogl::shaderc::online::arena::Arena;
use yakogl::shaderc::online::mali::snir::{product, product_bifrost};
use yakogl::shaderc::online::store;

/// The Mali-G31's GPU_ID.
const G31: u32 = 0x7093_0000;

/// (name, what `main` follows, the statements of `main`). The statements
/// read the `vec4` `v` and write the `vec4` `color`.
struct Form {
    name: String,
    decls: String,
    body: String,
}

/// The comment's short names, written out where they stand as a word.
fn spell(e: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut rest = e;
    while !rest.is_empty() {
        let n = rest.find(|c| !word(c)).unwrap_or(rest.len()).max(1);
        out += match &rest[..n] {
            "M" => "mat2(0.8,0.6,-0.6,0.8)",
            "C" => "mat2(cos(0.5),sin(0.5),-sin(0.5),cos(0.5))",
            "X" => "mat2(cos(0.5),0.6,-0.6,0.8)",
            "A" => "mat2(0.5+0.3,0.6,-0.6,0.4*2.0)",
            "u" => "vec2(1.0,2.0)",
            w => w,
        };
        rest = &rest[n..];
    }
    out
}

fn forms() -> Vec<Form> {
    let mut out = Vec::new();
    let mut add = |name: String, decls: String, body: String| out.push(Form { name, decls, body });

    /* (type, constant expression) */
    let mut consts: Vec<(&str, String)> = Vec::new();
    for e in [
        "M*u",
        "C*u",
        "X*u",
        "A*u",
        "mat2(2.0)*u",
        "mat2(1,2,3,4)*u",
        "mat2(vec2(0.8,0.6),vec2(-0.6,0.8))*u",
        "mat2(mat3(2.0))*u",
        "u*C",
        "u*X",
        "u*A",
        "C[0]",
        "X[0]",
        "A[0]",
        "(M+C)*u",
        "(M*C)[1]",
        "matrixCompMult(M,C)[0]",
        "M*u + vec2(0.5)",
        "M*u - C*vec2(2.0,1.0)",
        "normalize(M*u)",
        "true ? M*u : vec2(0.0)",
    ] {
        consts.push(("vec2", spell(e)));
    }
    for e in [
        "mat3(0.8,0.6,0.0,-0.6,0.8,0.0,0.0,0.0,1.0)*vec3(1.0,2.0,3.0)",
        "mat3(vec3(0.8,0.6,0.0),vec3(-0.6,0.8,0.0),vec3(0.0,0.0,1.0))*vec3(1.0,2.0,3.0)",
    ] {
        consts.push(("vec3", e.into()));
    }
    consts.push((
        "vec4",
        "mat4(1.0,0.0,0.0,0.0, 0.0,0.8,0.6,0.0, 0.0,-0.6,0.8,0.0, 0.1,0.2,0.3,1.0)*vec4(1.0,2.0,3.0,1.0)".into(),
    ));
    for m in ["M", "C", "X", "A", "mat2(2.0)", "mat2(1,2,3,4)", "mat2(vec2(0.8,0.6),vec2(-0.6,0.8))"] {
        consts.push(("float", spell(&format!("({m}*u).x"))));
        consts.push(("float", spell(&format!("dot({m}*u,vec2(1.0))"))));
    }
    consts.push(("float", spell("length(M*u)")));
    for (i, (ty, e)) in consts.iter().enumerate() {
        let value = match *ty {
            "vec2" => "vec4(k, k)",
            "vec3" => "vec4(k, 1.0)",
            _ => "k",
        };
        let body = format!("color = v * {value};");
        let decl = format!("const {ty} k = {e};");
        add(format!("const local {i}: {e}"), String::new(), format!("{decl} {body}"));
        add(format!("const global {i}: {e}"), decl.clone(), body.clone());
        add(format!("global {i}: {e}"), format!("{ty} k = {e};"), body.clone());
        add(
            format!("const in a function {i}: {e}"),
            format!("{ty} f() {{ {decl} return k; }}"),
            format!("{ty} k = f(); {body}"),
        );
    }

    let mu = spell("M*u");
    add(
        "const of a const".into(),
        String::new(),
        format!("const vec2 j = {mu}; const vec2 k = j*2.0; color = v * vec4(k, k);"),
    );
    add(
        "const structure".into(),
        "struct S { vec2 a; float b; };".into(),
        format!("const S k = S({mu}, 0.5); color = v * vec4(k.a, k.b, 1.0);"),
    );
    add(
        "const nested structure".into(),
        "struct S { vec2 a; float b; }; struct T { float c; S s; };".into(),
        format!("const T t = T(0.5, S({mu}, 0.5)); color = v * vec4(t.s.a, t.s.b, t.c);"),
    );
    add(
        "const in an if".into(),
        String::new(),
        format!("vec2 k = v.zw; if (v.x > 0.5) {{ const vec2 j = {mu}; k = j; }} color = v * vec4(k, k);"),
    );
    add(
        "const loop bound".into(),
        String::new(),
        format!(
            "const int n = int(dot({mu},vec2(1.0)) + 2.0); float s = 0.0; \
             for (int i = 0; i < n; i++) s += v.y*0.5; color = vec4(s);"
        ),
    );

    for e in ["C[0]", "X[0]", "A[0]", "u*C", "u*X", "u*A", "M*u + vec2(0.5)", "M*u - C*vec2(2.0,1.0)"] {
        let e = spell(e);
        add(format!("expression {e}"), String::new(), format!("color = v * vec4({e}, {e});"));
    }
    let len = spell("length(M*u)");
    add("expression length".into(), String::new(), format!("color = v * vec4({len});"));
    add("initializer".into(), String::new(), format!("float k = {len}; color = v * k;"));
    add("assignment".into(), String::new(), format!("float k; k = {len}; color = v * k;"));
    add("return value".into(), format!("float f() {{ return {len}; }}"), "color = v * f();".into());
    add("structure member".into(), "struct S { float a; };".into(), format!("S s = S({len}); color = v * s.a;"));
    for e in ["(M+C)*u", "(M*C)[1]", "true ? M*u : vec2(0.0)"] {
        let e = spell(e);
        add(
            format!("argument {e}"),
            "vec2 f(vec2 a) { return a * 0.5; }".into(),
            format!("vec2 k = f({e}); color = v * vec4(k, k);"),
        );
    }
    out
}

/// The vertex and fragment shaders with `f` in the stage `vertex` says.
fn pair(f: &Form, precision: &str, vertex: bool) -> (String, String) {
    let head = format!("precision {precision} float;");
    let Form { decls, body, .. } = f;
    if vertex {
        (
            format!(
                "{head} attribute vec4 a; varying vec4 c; {decls} \
                 void main() {{ vec4 v = a; vec4 color; {body} c = color; gl_Position = a; }}"
            ),
            format!("{head} varying vec4 c; void main() {{ gl_FragColor = c; }}"),
        )
    } else {
        (
            "attribute vec4 a; varying vec4 v; void main() { v = a; gl_Position = a; }".into(),
            format!("{head} varying vec4 v; {decls} void main() {{ vec4 color; {body} gl_FragColor = color; }}"),
        )
    }
}

#[test]
fn constant_matrix_expressions_are_taken() {
    /* the compiler's scratch and record cache are process-wide */
    let _one = store::test_lock();
    let mut buf = vec![0u8; 64 << 20];
    let mut bad = Vec::new();
    for f in forms() {
        for precision in ["highp", "mediump"] {
            for vertex in [true, false] {
                let (vs, fs) = pair(&f, precision, vertex);
                let src = || product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
                let at = format!("{}, {precision}, {}", f.name, if vertex { "vertex" } else { "fragment" });
                let _keep = store::begin_keep().expect("no compile holds the keep arena");
                let a = Arena::new(&mut buf);
                match product_bifrost::compile_pair(src(), G31, &a) {
                    Ok(_) => {}
                    Err(e) => bad.push(format!("{at}, arch 7: {e:?}")),
                }
                let a = Arena::new(&mut buf);
                match product::compile_program(src(), &a) {
                    Ok(_) => {}
                    Err(e) => bad.push(format!("{at}, arch 10: {e:?}")),
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} refused:\n{}", bad.len(), bad.join("\n"));
}
