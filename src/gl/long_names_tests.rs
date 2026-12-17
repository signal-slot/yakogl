// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Long varying, attribute, uniform and transform feedback names through
//! the GL API, compiled by the in-process compiler (issue #29187).
//!
//! The C records keep names in fixed fields: 32 bytes for a varying and an
//! attribute, 64 for a uniform, each with its NUL. A name the field cannot
//! hold is kept whole beside the record (`ShcNames`), and every by-name
//! path reads the whole name (`shaderc::varying_name`, `attrib_name`,
//! `uniform_row_name`): the link pairs the stages on it, the attribute
//! bindings and queries match and report it, and the transform feedback
//! rows keep it. Mapbox GL's `v_gamma_scale_size_fade_opacity` (31
//! characters, a field filled to its last byte) did not link before.
//!
//! The host cannot render: the verdicts are the link, the pairing the link
//! wrote into the records, the queries, and a draw the back end accepts.
//!
//! ```text
//! cargo test -p yakogl-gl --no-default-features --features host-test,gpu-powervr,shaderc-online long_names
//! cargo test -p yakogl-gl --no-default-features --features host-test,gpu-vivante,shaderc-online long_names
//! cargo test -p yakogl-gl --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table long_names
//! cargo test -p yakogl-gl --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table long_names
//! ```
#![allow(clippy::undocumented_unsafe_blocks)]

use super::consts::*;
use super::context::obj_index;
use super::draw::glDrawArrays;
use super::program::*;
use super::shader::*;
use super::types::*;
use super::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use crate::shaderc::ShcShader;
use crate::testutil::TestGl;
use std::ffi::CString;
use std::format;
use std::string::String;
use std::vec::Vec;

/// The in-process compiler for the length of a test.
struct BackEnd(*const crate::shaderc::ShcBackend);
impl Drop for BackEnd {
    fn drop(&mut self) {
        // SAFETY: restoring what was saved, under the suite's guard.
        unsafe { crate::shaderc::g_shaderc = self.0 };
    }
}

fn fresh() -> (TestGl, BackEnd) {
    let gl = TestGl::new(8, 8);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    (gl, be)
}

/// A name of `len` characters: `prefix`, then `x`s, then `tail`.
fn named(prefix: &str, len: usize, tail: &str) -> String {
    assert!(prefix.len() + tail.len() <= len);
    format!("{prefix}{}{tail}", "x".repeat(len - prefix.len() - tail.len()))
}

fn shader(ty: GLenum, text: &str) -> GLuint {
    let text = CString::new(text).unwrap();
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok != 1 {
            let mut log = [0u8; 1024];
            let mut n: GLsizei = 0;
            glGetShaderInfoLog(s, log.len() as GLsizei, &mut n, log.as_mut_ptr() as *mut GLchar);
            panic!("{text:?} did not compile: {}", String::from_utf8_lossy(&log[..n.max(0) as usize]));
        }
        s
    }
}

/// Link `vs` and `fs`, binding each `(index, name)` first. Returns the
/// program, the link status and the info log.
fn link(vs: &str, fs: &str, binds: &[(GLuint, &str)]) -> (GLuint, bool, String) {
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        for (i, n) in binds {
            let n = CString::new(*n).unwrap();
            glBindAttribLocation(p, *i, n.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        let mut log = [0u8; 1024];
        let mut len: GLsizei = 0;
        glGetProgramInfoLog(p, log.len() as GLsizei, &mut len, log.as_mut_ptr() as *mut GLchar);
        (p, ok == 1, String::from_utf8_lossy(&log[..len.max(0) as usize]).into_owned())
    }
}

fn program_iv(p: GLuint, pname: GLenum) -> GLint {
    let mut v = -1;
    unsafe { glGetProgramiv(p, pname, &mut v) };
    v
}

fn attrib_location(p: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    unsafe { glGetAttribLocation(p, n.as_ptr()) }
}

fn uniform_location(p: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    unsafe { glGetUniformLocation(p, n.as_ptr()) }
}

/// glGetActiveAttrib's or glGetActiveUniform's answer for `index`: the name
/// and the length the call reported.
fn active(p: GLuint, index: GLuint, attrib: bool) -> (String, GLsizei) {
    let mut buf = [0u8; 1024];
    let (mut len, mut size, mut ty) = (-1, -1, 0);
    unsafe {
        let name = buf.as_mut_ptr() as *mut GLchar;
        if attrib {
            glGetActiveAttrib(p, index, buf.len() as GLsizei, &mut len, &mut size, &mut ty, name);
        } else {
            glGetActiveUniform(p, index, buf.len() as GLsizei, &mut len, &mut size, &mut ty, name);
        }
    }
    (String::from_utf8_lossy(&buf[..len.max(0) as usize]).into_owned(), len)
}

/// Every active attribute's (or uniform's) name.
fn actives(p: GLuint, attrib: bool) -> Vec<String> {
    let n = program_iv(p, if attrib { GL_ACTIVE_ATTRIBUTES } else { GL_ACTIVE_UNIFORMS });
    (0..n as GLuint).map(|i| active(p, i, attrib).0).collect()
}

/// The program's linked stages.
fn stages(gl: &TestGl, p: GLuint) -> (ShcShader, ShcShader) {
    let pr = &gl.ctx().objs_ref().programs[obj_index(p)];
    (pr.rvs, pr.rfs)
}

/// Whether the link paired the fragment input `name` with the vertex output
/// of the same whole name: the record field each back end's link writes
/// from the pairing. The V3D links the two sources into one program by
/// their declarations, so it has no by-name record pairing to read; there
/// the link itself is the verdict.
fn paired(vs: &ShcShader, fs: &ShcShader, name: &str) -> bool {
    #[cfg(feature = "gpu-vivante")]
    {
        let n = |sh: &ShcShader, out: bool| {
            let rows = if out { sh.viv.num_out } else { sh.viv.num_in };
            (0..usize::from(rows)).find(|&i| {
                let whole = if out { crate::shaderc::viv_out_name(sh, i) } else { crate::shaderc::viv_in_name(sh, i) };
                whole == name.as_bytes()
            })
        };
        let (Some(o), Some(i)) = (n(vs, true), n(fs, false)) else { return false };
        fs.viv.vs_reg_of_in[i] == vs.viv.out[o].reg
    }
    #[cfg(feature = "gpu-v3d")]
    {
        let _ = (vs, fs, name);
        true
    }
    #[cfg(not(any(feature = "gpu-vivante", feature = "gpu-v3d")))]
    {
        let find = |sh: &ShcShader| {
            (0..usize::from(sh.num_varyings)).find(|&i| crate::shaderc::varying_name(sh, i) == name.as_bytes())
        };
        let (Some(o), Some(i)) = (find(vs), find(fs)) else { return false };
        fs.varyings[i].vtxout_off == vs.varyings[o].vtxout_off
    }
}

/// Draw one triangle with `p`, every attribute from one client array; the
/// back end must accept it.
fn draw(gl: &TestGl, p: GLuint) {
    static XYZW: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    gl.clear_recordings();
    unsafe {
        glUseProgram(p);
        for i in 0..program_iv(p, GL_ACTIVE_ATTRIBUTES) as GLuint {
            let (name, _) = active(p, i, true);
            let at = attrib_location(p, &name);
            assert!(at >= 0, "{name} has a location");
            glEnableVertexAttribArray(at as GLuint);
            glVertexAttribPointer(at as GLuint, 4, GL_FLOAT, GL_FALSE as GLboolean, 0, XYZW.as_ptr().cast());
        }
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(gl.draws().len(), 1, "the back end took the draw");
}

/// Varyings of 31 (Mapbox GL's `v_gamma_scale_size_fade_opacity`, which
/// fills the 32-byte field to its last byte), 32, 64 and 255 characters
/// link, each fragment input pairs with its own vertex output, and the
/// program draws.
///
/// Revert check: put back `link::reject_truncated_names` and the link fails
/// with "may have been truncated"; with the 31-character name alone it did.
#[test]
fn varyings_that_fill_or_pass_their_field_link_pair_and_draw() {
    let (gl, _be) = fresh();
    let names = [
        String::from("v_gamma_scale_size_fade_opacity"),
        named("v_32_", 32, ""),
        named("v_64_", 64, ""),
        named("v_255_", 255, ""),
    ];
    assert_eq!(names.iter().map(String::len).collect::<Vec<_>>(), [31, 32, 64, 255]);
    let decls: String = names.iter().map(|n| format!("varying highp vec4 {n};\n")).collect();
    let writes: String = names.iter().enumerate().map(|(i, n)| format!(" {n} = a_pos * {}.0;\n", i + 1)).collect();
    let vs = format!("attribute vec4 a_pos;\n{decls}void main() {{\n{writes} gl_Position = a_pos;\n}}\n");
    /* the fragment shader reads them in another order than they are written */
    let fs = format!(
        "precision highp float;\n{decls}void main() {{ gl_FragColor = {} + {} * 2.0 + {} * 3.0 + {} * 4.0; }}\n",
        names[3], names[1], names[0], names[2]
    );
    let (p, ok, log) = link(&vs, &fs, &[]);
    assert!(ok, "the program links: {log}");
    let (rvs, rfs) = stages(&gl, p);
    for n in &names {
        assert!(paired(&rvs, &rfs, n), "{n} pairs with its own output");
    }
    draw(&gl, p);
}

/// Two varyings whose names are the same for 40 characters, past the
/// field's 31, pair by their whole names: the fragment shader reads only
/// the second, which the vertex shader writes after the first.
///
/// Revert check: pair on the 32-byte fields (`util::name_bytes` in
/// `link::by_name`) and the input pairs with the first output.
#[test]
fn varyings_alike_past_the_field_pair_by_their_whole_names() {
    let (gl, _be) = fresh();
    let prefix = named("v_", 40, "");
    let (first, second) = (format!("{prefix}_first"), format!("{prefix}_second"));
    let vs = format!(
        "attribute vec4 a_pos;\nvarying highp vec4 {first};\nvarying highp vec2 {second};\n\
         void main() {{ {first} = a_pos; {second} = a_pos.yx; gl_Position = a_pos; }}\n"
    );
    let fs = format!(
        "precision highp float;\nvarying highp vec2 {second};\n\
         void main() {{ gl_FragColor = vec4({second}, 0.0, 1.0); }}\n"
    );
    let (p, ok, log) = link(&vs, &fs, &[]);
    assert!(ok, "the program links: {log}");
    let (rvs, rfs) = stages(&gl, p);
    assert!(paired(&rvs, &rfs, &second), "the input pairs with the output of its whole name");
    draw(&gl, p);
}

/// Attributes of 31, 40 and 200 characters, two of them alike for 40:
/// glBindAttribLocation binds each by its whole name, glGetAttribLocation
/// finds each (and nothing for the field's 31 bytes), glGetActiveAttrib
/// reports each whole with its length, and
/// GL_ACTIVE_ATTRIBUTE_MAX_LENGTH counts the longest with its NUL.
///
/// Revert check: keep glBindAttribLocation's names in the 32-byte field
/// only (`set_bind_name` without the heap copy) and the two names alike
/// for 40 characters bind as one; read glGetActiveAttrib's name from the
/// field and it reports 31 characters.
#[test]
fn long_attribute_names_bind_locate_and_report_whole() {
    let (gl, _be) = fresh();
    let a31 = named("a_full_", 31, "");
    let alike = named("a_", 40, "");
    let (left, right) = (format!("{alike}_left"), format!("{alike}_right"));
    let a200 = named("a_", 200, "");
    let vs = format!(
        "attribute vec4 {a31};\nattribute vec4 {left};\nattribute vec4 {right};\nattribute vec4 {a200};\n\
         void main() {{ gl_Position = {a31} + {left} * 2.0 + {right} * 3.0 + {a200} * 4.0; }}\n"
    );
    let fs = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    let binds = [(7, a31.as_str()), (5, left.as_str()), (3, right.as_str()), (9, a200.as_str())];
    let (p, ok, log) = link(&vs, fs, &binds);
    assert!(ok, "the program links: {log}");
    for (at, name) in binds {
        assert_eq!(attrib_location(p, name), at as GLint, "{name} is where it was bound");
    }
    assert_eq!(attrib_location(p, &left[..31]), -1, "the field's 31 bytes name no attribute");
    let mut got = actives(p, true);
    got.sort();
    let mut want = std::vec![a31.clone(), left.clone(), right.clone(), a200.clone()];
    want.sort();
    assert_eq!(got, want, "every name whole");
    for i in 0..4 {
        let (name, len) = active(p, i, true);
        assert_eq!(len as usize, name.len());
    }
    assert_eq!(program_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH), 201);
    draw(&gl, p);
}

/// Uniform names past the 64-byte field, a struct array's member paths
/// among them: glGetUniformLocation finds each path, each at its own
/// location; glGetActiveUniform reports each whole; and
/// GL_ACTIVE_UNIFORM_MAX_LENGTH counts the longest with its NUL. A varying
/// of 40 characters in the same program (Mapbox GL's shaders have both)
/// links beside them.
///
/// Revert check: read `shaderc::uniform_row_name` from the field alone and
/// the 70-character uniform is not found and is reported cut at 63.
#[test]
fn long_uniform_names_and_struct_array_paths_locate_and_report_whole() {
    let (gl, _be) = fresh();
    let u70 = named("u_", 70, "");
    let s = named("u_s_", 60, "");
    let member = named("m_", 40, "");
    let v40 = named("v_", 40, "");
    let vs = format!(
        "attribute vec4 a_pos;\nvarying highp vec4 {v40};\n\
         void main() {{ {v40} = a_pos; gl_Position = a_pos; }}\n"
    );
    let fs = format!(
        "precision highp float;\nstruct S {{ vec4 {member}; float f; }};\nuniform S {s}[2];\n\
         uniform vec4 {u70};\nvarying highp vec4 {v40};\n\
         void main() {{ gl_FragColor = {u70} + {s}[0].{member} + {s}[1].{member} * {s}[1].f + {v40}; }}\n"
    );
    let (p, ok, log) = link(&vs, &fs, &[]);
    assert!(ok, "the program links: {log}");
    let paths =
        [u70.clone(), format!("{s}[0].{member}"), format!("{s}[1].{member}"), format!("{s}[0].f"), format!("{s}[1].f")];
    let locs: Vec<GLint> = paths.iter().map(|n| uniform_location(p, n)).collect();
    assert!(locs.iter().all(|&l| l >= 0), "every path has a location: {locs:?}");
    let mut sorted = locs.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), paths.len(), "each its own: {locs:?}");
    assert_eq!(uniform_location(p, &u70[..63]), -1, "the field's 63 bytes name no uniform");
    let got = actives(p, false);
    assert!(got.contains(&u70), "{u70} is reported whole: {got:?}");
    assert!(got.iter().any(|n| n.starts_with(&format!("{s}[")) && n.ends_with(&member)), "{got:?}");
    let longest = got.iter().map(String::len).max().unwrap();
    assert!(longest >= paths[1].len(), "{got:?}");
    assert_eq!(program_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH), longest as GLint + 1);
    let (rvs, rfs) = stages(&gl, p);
    assert!(paired(&rvs, &rfs, &v40));
}

/// A program binary keeps glBindAttribLocation's whole names: a binding of
/// a 200-character name comes back with the binary, and the program loaded
/// from it finds the attribute where it was bound.
///
/// Revert check: write the binding names with the format's old u8 length
/// of at most 31 and no binary is kept (GL_PROGRAM_BINARY_LENGTH 0).
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_program_binary_keeps_a_long_binding_name() {
    use super::es3::{glGetProgramBinary, glProgramBinary};
    let (_gl, _be) = fresh();
    let a200 = named("a_", 200, "");
    let vs =
        format!("attribute vec4 a_pos;\nattribute vec4 {a200};\nvoid main() {{ gl_Position = a_pos + {a200}; }}\n");
    let fs = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    let (p, ok, log) = link(&vs, fs, &[(6, a200.as_str()), (2, "a_pos")]);
    assert!(ok, "the program links: {log}");
    let len = program_iv(p, GL_PROGRAM_BINARY_LENGTH);
    assert!(len > 0, "a binary is kept");
    let mut bytes = std::vec![0u8; len as usize];
    let (mut got, mut format) = (0, 0);
    unsafe { glGetProgramBinary(p, len, &mut got, &mut format, bytes.as_mut_ptr().cast()) };
    assert_eq!(got, len);
    let q = unsafe { glCreateProgram() };
    unsafe { glProgramBinary(q, format, bytes.as_ptr().cast(), len) };
    assert_eq!(program_iv(q, GL_LINK_STATUS), 1, "the binary loads");
    assert_eq!(attrib_location(q, &a200), 6, "the whole name was bound in the binary");
    assert_eq!(attrib_location(q, "a_pos"), 2);
}

/// A transform feedback varying of 100 characters links,
/// glGetTransformFeedbackVarying reports it whole, and
/// GL_TRANSFORM_FEEDBACK_VARYING_MAX_LENGTH counts it with its NUL.
///
/// Revert check: put back the 64-byte `TfRow::name` and the link fails
/// with "Transform feedback varying ... undeclared.".
#[cfg(not(feature = "report-es2"))]
#[test]
fn a_long_transform_feedback_varying_links_and_reports_whole() {
    use super::es3::{glGetTransformFeedbackVarying, glTransformFeedbackVaryings};
    let (_gl, _be) = fresh();
    let v100 = named("v_", 100, "");
    let vs = format!(
        "#version 300 es\nin vec4 a_pos;\nout highp vec4 {v100};\n\
         void main() {{ {v100} = a_pos * 2.0; gl_Position = a_pos; }}\n"
    );
    let fs = "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, shader(GL_VERTEX_SHADER, &vs));
        glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
        let name = CString::new(v100.as_str()).unwrap();
        let names = [name.as_ptr()];
        glTransformFeedbackVaryings(p, 1, names.as_ptr(), GL_INTERLEAVED_ATTRIBS);
        glLinkProgram(p);
        p
    };
    assert_eq!(program_iv(p, GL_LINK_STATUS), 1);
    assert_eq!(program_iv(p, GL_TRANSFORM_FEEDBACK_VARYING_MAX_LENGTH), 101);
    let mut buf = [0u8; 256];
    let (mut len, mut size, mut ty) = (-1, -1, 0);
    unsafe {
        glGetTransformFeedbackVarying(
            p,
            0,
            buf.len() as GLsizei,
            &mut len,
            &mut size,
            &mut ty,
            buf.as_mut_ptr() as *mut GLchar,
        )
    };
    assert_eq!(&buf[..len as usize], v100.as_bytes());
    assert_eq!((size, ty), (1, GL_FLOAT_VEC4));
}
