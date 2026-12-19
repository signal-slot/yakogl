// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Every address register (a0) read of a dEQP-GLES2 dynamic-indexing shader
//! reads a component that the `movar`/`movai` reaching it wrote.
//!
//! Why: the ST part's hwdb row lacks
//! `gcFEATURE_BIT_SH_MOVAI_MOVAR_UNUSED_COMPONENTS_WRITE_DIRTY_DATA_FIX`
//! (`movai_movar_dirty_data_fix` false in src/core/gpu/vivante/profile.rs;
//! true on the i.MX8MP's GC7000UL). By its name, a `movar`/`movai` that
//! writes only some components of a0 leaves the other components dirty on
//! the ST part. Code that writes a0.x and then indexes through a0.y (or any
//! component it did not write) would read garbage there and be right on the
//! X2, the shape of a DK-only dynamic-indexing failure (issue #1281). This
//! file pins that the online compiler never emits that shape for the shaders
//! of dEQP's shaders.indexing.* dynamic cases, so those DK failures cannot
//! come from the erratum and need another cause.
//!
//! The shader texts are VK-GL-CTS's (modules/gles2/functional/
//! es2fShaderIndexingTests.cpp), written here as its templates with the
//! same `${...}` parameters and specialised the way the CTS does:
//! varying_array, uniform_array, tmp_array (dynamic, static and loop write
//! and read), vector_subscript and matrix_subscript, vertex and fragment.
//!
//! The check is on the decoded code (`decode::decode_instr`): an a0 write is
//! a `movar` or `movai` with its write mask; an a0 read is a register source
//! or a destination whose addressing mode is `[a.x]`..`[a.w]` (an immediate
//! source's mode bits are its type, not a read). A read is checked against
//! every write that can reach it: the previous write in program order, and,
//! inside a loop (a backward branch), every write of the loop body too.
//!
//! What it found: the online compiler emits no `movar`/`movai` and no
//! a0-relative operand for any shader of the set, on either row. A dynamic
//! uniform-array read is an `imullo0`/`add`/`load` from the uniform block's
//! memory copy (select.rs, `ir::Op::LoadUniformIdx`), and dynamic temporary,
//! varying, vector and matrix indexing are `cmp`/`select` chains. So the
//! erratum has nothing to act on there. The check still means something if
//! a later change routes indexing through a0, and the second test shows the
//! checker finds the shape it is for.
//!
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_st_a0_writes
//!
//! gate: test host-test,vivante-st,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online

#![cfg(all(feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::c_char;
use yakogl::shaderc::online::vivante::decode::decode_instr;
use yakogl::shaderc::online::vivante::isa::Instr;
use yakogl::shaderc::online::vivante::listing::instr_text;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/* ---- createVaryingArrayCase (dynamic write in the vertex, dynamic read in the fragment) ---- */

const VARYING_ARRAY_VS_DYNAMIC: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
varying ${PRECISION} ${VAR_TYPE} var[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    var[ui_zero]  = ${VAR_TYPE}(a_coords);\n\
    var[ui_one]   = ${VAR_TYPE}(a_coords) * 0.5;\n\
    var[ui_two]   = ${VAR_TYPE}(a_coords) * 0.25;\n\
    var[ui_three] = ${VAR_TYPE}(a_coords) * 0.125;\n\
}\n";

const VARYING_ARRAY_VS_DYNAMIC_LOOP: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
uniform mediump int ui_four;\n\
varying ${PRECISION} ${VAR_TYPE} var[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    ${PRECISION} ${VAR_TYPE} coords = ${VAR_TYPE}(a_coords);\n\
    for (int i = 0; i < ui_four; i++)\n\
    {\n\
        var[i] = ${VAR_TYPE}(coords);\n\
        coords = coords * 0.5;\n\
    }\n\
}\n";

const VARYING_ARRAY_FS_DYNAMIC: &str = "precision mediump int;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
varying ${PRECISION} ${VAR_TYPE} var[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
    res += var[ui_zero];\n\
    res += var[ui_one];\n\
    res += var[ui_two];\n\
    res += var[ui_three];\n\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

const VARYING_ARRAY_FS_DYNAMIC_LOOP: &str = "precision mediump int;\n\
uniform int ui_four;\n\
varying ${PRECISION} ${VAR_TYPE} var[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
    for (int i = 0; i < ui_four; i++)\n\
        res += var[i];\n\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

/* ---- createUniformArrayCase (the stage that reads, dynamic and dynamic loop) ---- */

const UNIFORM_ARRAY_VS_DYNAMIC: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
varying mediump vec4 v_color;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
uniform ${PRECISION} ${VAR_TYPE} u_arr[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
    res += u_arr[ui_zero];\n\
    res += u_arr[ui_one];\n\
    res += u_arr[ui_two];\n\
    res += u_arr[ui_three];\n\
    v_color = vec4(res${PADDING});\n\
}\n";

const UNIFORM_ARRAY_FS_DYNAMIC: &str = "varying mediump vec4 v_coords;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
uniform ${PRECISION} ${VAR_TYPE} u_arr[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
    res += u_arr[ui_zero];\n\
    res += u_arr[ui_one];\n\
    res += u_arr[ui_two];\n\
    res += u_arr[ui_three];\n\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

const UNIFORM_ARRAY_FS_DYNAMIC_LOOP: &str = "varying mediump vec4 v_coords;\n\
uniform mediump int ui_four;\n\
uniform ${PRECISION} ${VAR_TYPE} u_arr[${ARRAY_LEN}];\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
    for (int i = 0; i < ui_four; i++)\n\
        res += u_arr[i];\n\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

/* ---- createTmpArrayCase: ${WRITE} and ${READ} are the write and read blocks below ---- */

const TMP_ARRAY_VS: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
varying mediump vec4 v_color;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
uniform mediump int ui_four;\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    ${PRECISION} ${VAR_TYPE} coords = ${VAR_TYPE}(a_coords);\n\
    ${PRECISION} ${VAR_TYPE} arr[${ARRAY_LEN}];\n\
${WRITE}\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
${READ}\
    v_color = vec4(res${PADDING});\n\
}\n";

const TMP_ARRAY_FS: &str = "varying mediump vec4 v_coords;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
uniform mediump int ui_four;\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} coords = ${VAR_TYPE}(v_coords);\n\
    ${PRECISION} ${VAR_TYPE} arr[${ARRAY_LEN}];\n\
${WRITE}\
    ${PRECISION} ${VAR_TYPE} res = ${VAR_TYPE}(0.0);\n\
${READ}\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

const TMP_WRITE_STATIC: &str = "    arr[0] = ${VAR_TYPE}(coords);\n\
    arr[1] = ${VAR_TYPE}(coords) * 0.5;\n\
    arr[2] = ${VAR_TYPE}(coords) * 0.25;\n\
    arr[3] = ${VAR_TYPE}(coords) * 0.125;\n";

const TMP_WRITE_DYNAMIC: &str = "    arr[ui_zero]  = ${VAR_TYPE}(coords);\n\
    arr[ui_one]   = ${VAR_TYPE}(coords) * 0.5;\n\
    arr[ui_two]   = ${VAR_TYPE}(coords) * 0.25;\n\
    arr[ui_three] = ${VAR_TYPE}(coords) * 0.125;\n";

const TMP_WRITE_DYNAMIC_LOOP: &str = "    for (int i = 0; i < ui_four; i++)\n\
    {\n\
        arr[i] = ${VAR_TYPE}(coords);\n\
        coords = coords * 0.5;\n\
    }\n";

const TMP_READ_STATIC: &str = "    res += arr[0];\n\
    res += arr[1];\n\
    res += arr[2];\n\
    res += arr[3];\n";

const TMP_READ_DYNAMIC: &str = "    res += arr[ui_zero];\n\
    res += arr[ui_one];\n\
    res += arr[ui_two];\n\
    res += arr[ui_three];\n";

const TMP_READ_DYNAMIC_LOOP: &str = "    for (int i = 0; i < ui_four; i++)\n\
        res += arr[i];\n";

/* ---- createVectorSubscriptCase (dynamic write and read; vec2 has no ui_two/ui_three) ---- */

const VECTOR_SUBSCRIPT_VS: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
varying mediump vec3 v_color;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    ${PRECISION} ${VAR_TYPE} coords = ${VAR_TYPE}(a_coords);\n\
    ${PRECISION} ${VAR_TYPE} tmp;\n\
${WRITE}\
    ${PRECISION} float res = 0.0;\n\
${READ}\
    v_color = vec3(res);\n\
}\n";

const VECTOR_SUBSCRIPT_FS: &str = "varying mediump vec4 v_coords;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
\n\
void main()\n\
{\n\
    ${PRECISION} ${VAR_TYPE} coords = ${VAR_TYPE}(v_coords);\n\
    ${PRECISION} ${VAR_TYPE} tmp;\n\
${WRITE}\
    ${PRECISION} float res = 0.0;\n\
${READ}\
    gl_FragColor = vec4(vec3(res), 1.0);\n\
}\n";

/// `(write, read)` blocks of vector_subscript per length: COMPONENT and
/// SUBSCRIPT_DYNAMIC as the CTS emits them.
fn vector_blocks(len: usize) -> [(String, String); 3] {
    let lanes = ["x", "y", "z", "w"];
    let scale = ["", " * 0.5", " * 0.25", " * 0.125"];
    let idx = ["ui_zero", "ui_one", "ui_two", "ui_three"];
    let pad = ["  ", "   ", "   ", " "];
    let (mut wc, mut wd, mut rc, mut rd) = (String::new(), String::new(), String::new(), String::new());
    for k in 0..len {
        wc += &format!("    tmp.{} = coords.{}{};\n", lanes[k], lanes[k], scale[k]);
        wd += &format!("    tmp[{}]{}= coords.{}{};\n", idx[k], pad[k], lanes[k], scale[k]);
        rc += &format!("    res += tmp.{};\n", lanes[k]);
        rd += &format!("    res += tmp[{}];\n", idx[k]);
    }
    [(wd.clone(), rd.clone()), (wc, rd), (wd, rc)]
}

/* ---- createMatrixSubscriptCase (dynamic write and read) ---- */

const MATRIX_SUBSCRIPT_VS: &str = "attribute highp vec4 a_position;\n\
attribute highp vec4 a_coords;\n\
varying mediump vec4 v_color;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
\n\
void main()\n\
{\n\
    gl_Position = a_position;\n\
    ${PRECISION} vec4 coords = a_coords;\n\
    ${PRECISION} ${MAT_TYPE} tmp;\n\
${WRITE}\
    ${PRECISION} ${VEC_TYPE} res = ${VEC_TYPE}(0.0);\n\
${READ}\
    v_color = vec4(res${PADDING});\n\
}\n";

const MATRIX_SUBSCRIPT_FS: &str = "varying mediump vec4 v_coords;\n\
uniform mediump int ui_zero, ui_one, ui_two, ui_three;\n\
\n\
void main()\n\
{\n\
    ${PRECISION} vec4 coords = v_coords;\n\
    ${PRECISION} ${MAT_TYPE} tmp;\n\
${WRITE}\
    ${PRECISION} ${VEC_TYPE} res = ${VEC_TYPE}(0.0);\n\
${READ}\
    gl_FragColor = vec4(res${PADDING});\n\
}\n";

fn matrix_blocks(n: usize) -> (String, String) {
    let idx = ["ui_zero", "ui_one", "ui_two", "ui_three"];
    let pad = ["  ", "   ", "   ", " "];
    let src = ["coords", "coords.yzwx", "coords.zwxy", "coords.wxyz"];
    let scale = ["", " * 0.5", " * 0.25", " * 0.125"];
    let (mut w, mut r) = (String::new(), String::new());
    for k in 0..n {
        w += &format!("    tmp[{}]{}= ${{VEC_TYPE}}({}){};\n", idx[k], pad[k], src[k], scale[k]);
        r += &format!("    res += tmp[{}];\n", idx[k]);
    }
    (w, r)
}

/// The CTS's `${PADDING}` for a result of `n` components.
fn padding(n: usize) -> &'static str {
    ["", ", 0.0, 0.0, 1.0", ", 0.0, 1.0", ", 1.0", ""][n]
}

const VEC_TYPES: [&str; 4] = ["float", "vec2", "vec3", "vec4"];

fn specialise(template: &str, params: &[(&str, &str)]) -> String {
    let mut s = template.to_string();
    /* WRITE and READ first: their blocks carry ${VAR_TYPE} / ${VEC_TYPE} too */
    for key in ["WRITE", "READ"] {
        if let Some((_, v)) = params.iter().find(|(k, _)| *k == key) {
            s = s.replace(&format!("${{{key}}}"), v);
        }
    }
    for (k, v) in params {
        s = s.replace(&format!("${{{k}}}"), v);
    }
    assert!(!s.contains("${"), "a template parameter is left in:\n{s}");
    s
}

/// Every shader of the set: (name as dEQP-like path, stage, text).
fn shaders() -> Vec<(String, u32, String)> {
    let mut out = Vec::new();
    for (n, ty) in VEC_TYPES.iter().enumerate() {
        let p = |extra: &[(&'static str, String)]| -> Vec<(&'static str, String)> {
            let mut v = vec![
                ("VAR_TYPE", ty.to_string()),
                ("ARRAY_LEN", "4".to_string()),
                ("PRECISION", "mediump".to_string()),
                ("PADDING", padding(n + 1).to_string()),
            ];
            v.extend(extra.iter().cloned());
            v
        };
        let mut add = |name: String, stage: u32, t: &str, extra: &[(&'static str, String)]| {
            let params = p(extra);
            let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
            out.push((name, stage, specialise(t, &refs)));
        };
        add(format!("varying_array.{ty}_dynamic_write vertex"), SHC_STAGE_VERTEX, VARYING_ARRAY_VS_DYNAMIC, &[]);
        add(
            format!("varying_array.{ty}_dynamic_loop_write vertex"),
            SHC_STAGE_VERTEX,
            VARYING_ARRAY_VS_DYNAMIC_LOOP,
            &[],
        );
        add(format!("varying_array.{ty}_dynamic_read fragment"), SHC_STAGE_FRAGMENT, VARYING_ARRAY_FS_DYNAMIC, &[]);
        add(
            format!("varying_array.{ty}_dynamic_loop_read fragment"),
            SHC_STAGE_FRAGMENT,
            VARYING_ARRAY_FS_DYNAMIC_LOOP,
            &[],
        );
        add(format!("uniform_array.{ty}_dynamic_read_vertex"), SHC_STAGE_VERTEX, UNIFORM_ARRAY_VS_DYNAMIC, &[]);
        add(format!("uniform_array.{ty}_dynamic_read_fragment"), SHC_STAGE_FRAGMENT, UNIFORM_ARRAY_FS_DYNAMIC, &[]);
        add(
            format!("uniform_array.{ty}_dynamic_loop_read_fragment"),
            SHC_STAGE_FRAGMENT,
            UNIFORM_ARRAY_FS_DYNAMIC_LOOP,
            &[],
        );
        let tmp = [
            ("static_write_dynamic_read", TMP_WRITE_STATIC, TMP_READ_DYNAMIC),
            ("dynamic_write_static_read", TMP_WRITE_DYNAMIC, TMP_READ_STATIC),
            ("dynamic_write_dynamic_read", TMP_WRITE_DYNAMIC, TMP_READ_DYNAMIC),
            ("dynamic_loop_write_dynamic_read", TMP_WRITE_DYNAMIC_LOOP, TMP_READ_DYNAMIC),
            ("dynamic_write_dynamic_loop_read", TMP_WRITE_DYNAMIC, TMP_READ_DYNAMIC_LOOP),
            ("dynamic_loop_write_dynamic_loop_read", TMP_WRITE_DYNAMIC_LOOP, TMP_READ_DYNAMIC_LOOP),
        ];
        for (case, w, r) in tmp {
            let extra = [("WRITE", w.to_string()), ("READ", r.to_string())];
            add(format!("tmp_array.{ty}_{case}_vertex"), SHC_STAGE_VERTEX, TMP_ARRAY_VS, &extra);
            add(format!("tmp_array.{ty}_{case}_fragment"), SHC_STAGE_FRAGMENT, TMP_ARRAY_FS, &extra);
        }
        if n >= 1 {
            let cases =
                ["subscript_write_subscript_read", "component_write_subscript_read", "subscript_write_component_read"];
            for (case, (w, r)) in cases.iter().zip(vector_blocks(n + 1)) {
                let extra = [("WRITE", w), ("READ", r)];
                add(format!("vector_subscript.{ty}_{case}_vertex"), SHC_STAGE_VERTEX, VECTOR_SUBSCRIPT_VS, &extra);
                add(format!("vector_subscript.{ty}_{case}_fragment"), SHC_STAGE_FRAGMENT, VECTOR_SUBSCRIPT_FS, &extra);
            }
            let mat = format!("mat{}", n + 1);
            let (w, r) = matrix_blocks(n + 1);
            let extra = [("WRITE", w), ("READ", r), ("MAT_TYPE", mat.clone()), ("VEC_TYPE", ty.to_string())];
            add(
                format!("matrix_subscript.{mat}_dynamic_write_dynamic_read_vertex"),
                SHC_STAGE_VERTEX,
                MATRIX_SUBSCRIPT_VS,
                &extra,
            );
            add(
                format!("matrix_subscript.{mat}_dynamic_write_dynamic_read_fragment"),
                SHC_STAGE_FRAGMENT,
                MATRIX_SUBSCRIPT_FS,
                &extra,
            );
        }
    }
    out
}

fn compile(stage: u32, src: &str) -> Vec<Instr> {
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}\n{src}");
    // SAFETY: the compile filled `usc` with `usc_dw` dwords.
    let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
    words.chunks(4).map(|q| decode_instr(&q.try_into().expect("four dwords")).expect("decodes")).collect()
}

/// The a0 components (bit 0 = x) an instruction reads through its sources'
/// and destination's addressing modes.
fn a0_reads(ins: &Instr) -> u8 {
    let lane = |amode: u8| if (1..=4).contains(&amode) { 1u8 << (amode - 1) } else { 0 };
    let mut m = 0;
    for n in 0..3 {
        if let Some(s) = ins.src(n) {
            if !s.is_immediate() {
                m |= lane(s.amode);
            }
        }
    }
    if !is_a0_write(ins) {
        if let Some(d) = ins.dst() {
            m |= lane(d.amode);
        }
    }
    m
}

fn is_a0_write(ins: &Instr) -> bool {
    matches!(ins.op().name, "movar" | "movai")
}

fn is_branch(ins: &Instr) -> bool {
    ins.op().meta == "cf" && ins.op().name != "call"
}

/// Faults of one listing: for each a0 read, a write that can reach it and
/// leaves a read component out, or no write before it at all.
fn faults(code: &[Instr]) -> Vec<String> {
    let mut out = Vec::new();
    /* loops: [target, branch] of every backward branch */
    let loops: Vec<(usize, usize)> = code
        .iter()
        .enumerate()
        .filter(|(_, ins)| is_branch(ins))
        .filter_map(|(k, ins)| ins.get("TARGET").map(|t| (t as usize, k)))
        .filter(|&(t, k)| t <= k)
        .collect();
    for (j, ins) in code.iter().enumerate() {
        let need = a0_reads(ins);
        if need == 0 {
            continue;
        }
        /* the previous write in program order */
        let mut reaching: Vec<usize> = (0..j).rev().find(|&i| is_a0_write(&code[i])).into_iter().collect();
        /* inside a loop, a write later in the body reaches the read through the back edge */
        for &(t, k) in &loops {
            if t <= j && j <= k {
                reaching.extend((j..=k).filter(|&i| is_a0_write(&code[i])));
            }
        }
        if reaching.is_empty() {
            out.push(format!("instruction {j} reads a0 mask {need:#x} with no movar/movai before it"));
        }
        for i in reaching {
            let wm = code[i].dst().map_or(0, |d| d.write_mask);
            if need & !wm != 0 {
                out.push(format!(
                    "instruction {i} writes a0 mask {wm:#x}; instruction {j} reads a0 mask {need:#x} through it"
                ));
            }
        }
    }
    out
}

fn listing(code: &[Instr]) -> String {
    let mut s = String::new();
    for (i, ins) in code.iter().enumerate() {
        instr_text(&mut s, i, ins).expect("a String takes the listing");
        s.push('\n');
    }
    s
}

/// One test over the whole set in a fixed order: the compile cache is
/// single-threaded by contract.
#[test]
fn no_a0_read_of_a_component_its_movar_left_unwritten() {
    let mut bad = Vec::new();
    for (name, stage, src) in shaders() {
        let code = compile(stage, &src);
        let f = faults(&code);
        if !f.is_empty() {
            bad.push(format!("{name}:\n  {}\n{}", f.join("\n  "), listing(&code)));
        }
    }
    assert!(bad.is_empty(), "partial a0 writes read back:\n{}", bad.join("\n"));
}

/// The check itself finds the shape it is for, so a pass above is not a
/// checker that sees no a0 access: `movar a.x` then a read through `[a.y]`
/// is a fault, a read through `[a.x]` is not, and a read with no `movar`
/// before it is one.
#[test]
fn the_check_finds_a_read_of_a_component_left_unwritten() {
    use yakogl::shaderc::online::vivante::build::{Builder, Dst, Src, RGROUP_TEMP};
    let movar = |mask: u8| {
        Builder::new("movar").dst(Dst::address(mask)).src(2, Src::reg(RGROUP_TEMP, 1)).build().expect("movar builds")
    };
    let read = |amode: u8| {
        let mut s = Src::reg(RGROUP_TEMP, 4);
        s.amode = amode;
        Builder::new("mov").dst(Dst::reg(2, 0xf)).src(2, s).build().expect("mov builds")
    };
    for (amode, lane) in [(1u8, 0x1u8), (2, 0x2), (3, 0x4), (4, 0x8)] {
        assert_eq!(
            a0_reads(&read(amode)),
            lane,
            "[a.{}] decodes as a read of lane {lane:#x}",
            "xyzw".as_bytes()[amode as usize - 1] as char
        );
    }
    assert!(faults(&[movar(0x1), read(1)]).is_empty());
    assert!(faults(&[movar(0xf), read(4)]).is_empty());
    assert_eq!(faults(&[movar(0x1), read(2)]).len(), 1, "a.x written, a.y read");
    assert_eq!(faults(&[movar(0x3), read(1), movar(0x1), read(2)]).len(), 1, "the nearer write reaches");
    assert_eq!(faults(&[read(1)]).len(), 1, "a read with no write before it");
}
