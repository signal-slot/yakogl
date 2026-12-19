// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! uniforms, blocks and samplers as the draw and the queries see them.

use super::*;

/// The dwords of the uniform row named `name` as a recorded draw hands
/// them to stage `sh`'s code. A stage that reads its blocks in place
/// (`shaderc::block_reads_in_place`: the PowerVR's online compiler and the
/// GC7000, docs/notes/gc-ubo-const-limit.md §9) gets no block member in its
/// array: each dword comes from the byte `ShcBlockMember::byte_of` names
/// in the range bound to the member's block (`ubos`), 0 past the range, as
/// its code reads it. Any other row comes from the stage's array (`flat`).
/// So a check reads the same values on every GPU (as tests/es3_ubo.rs).
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[cfg(not(feature = "report-es2"))]
fn row_as_drawn(
    sh: &crate::shaderc::ShcShader,
    flat: &[u32],
    ubos: &[crate::backend::GlesUbo],
    name: &str,
) -> std::vec::Vec<u32> {
    let table = sh.uniform_table();
    let ri = table.iter().position(|u| util::name_bytes(&u.name) == name.as_bytes()).expect("row");
    let row = &table[ri];
    let (at, n) = (usize::from(row.dword_off), usize::from(row.dwords));
    if crate::shaderc::block_reads_in_place(sh).is_some() {
        let t = crate::shaderc::uniform_blocks(sh);
        assert_eq!(ubos.len(), t.blocks.len(), "a range for each block of the stage");
        for (blk, u) in t.blocks.iter().zip(ubos) {
            if let Some(m) = t.members_of(blk).iter().find(|m| usize::from(m.row) == ri) {
                return (0..n as u32)
                    .map(|rel| match m.byte_of(row.dwords, rel) {
                        Some(b) if !u.cpu.is_null() && u64::from(b) + 4 <= u64::from(u.bytes) => {
                            // SAFETY: inside the bound range, whose buffer
                            // the test keeps alive.
                            unsafe { (u.cpu as *const u8).add(b as usize).cast::<u32>().read_unaligned() }
                        }
                        _ => 0,
                    })
                    .collect();
            }
        }
    }
    flat[at..at + n].to_vec()
}

/// ES 3.0 uniform blocks end to end on the in-process compiler: the
/// program's blocks and their members as the queries report them, the
/// members hidden from glGetUniformLocation, and a draw filling each
/// stage's block from the range bound to the block's binding point -- a
/// row-major matrix transposed, an array element at its std140 stride.
///
/// Revert check: drop the `fill_uniform_blocks` and `bind_uniform_blocks`
/// calls in `draw` and the members read as zeros.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn uniform_blocks_are_queried_bound_and_filled_at_draw() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new(
        "#version 300 es\nlayout(std140) uniform Xf { mat4 mvp; } xf;\nin vec4 a_pos;\n\
         void main() { gl_Position = xf.mvp * a_pos; }\n",
    )
    .unwrap();
    let fs = CString::new(
        "#version 300 es\nprecision highp float;\n\
         layout(std140) uniform Colours { vec4 tint; layout(row_major) mat2 rm; float f[2]; bool on; } col;\n\
         layout(location = 0) out vec4 o;\n\
         void main() { o = col.on ? col.tint + vec4(col.rm[0], col.f[1], 0.0) : vec4(0.0); }\n",
    )
    .unwrap();
    let shader = |ty: GLenum, text: &CString| {
        // SAFETY: plain GL calls on a handle this test owns.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{:?} did not compile", text);
            s
        }
    };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    let iv = |p: GLuint, pname: GLenum| {
        let mut x: GLint = -9;
        // SAFETY: one GLint.
        unsafe { glGetProgramiv(p, pname, &mut x) };
        x
    };
    // SAFETY: plain GL calls on handles this test owns; every out pointer
    // has room for what is asked.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        assert_eq!(iv(p, GL_LINK_STATUS), 1);
        assert_eq!(iv(p, GL_ACTIVE_UNIFORM_BLOCKS), 2);
        assert_eq!(iv(p, GL_ACTIVE_UNIFORM_BLOCK_MAX_NAME_LENGTH), 8);
        assert_eq!(glGetUniformBlockIndex(p, c"Xf".as_ptr()), 0);
        assert_eq!(glGetUniformBlockIndex(p, c"Colours".as_ptr()), 1);
        assert_eq!(glGetUniformBlockIndex(p, c"col".as_ptr()), GL_INVALID_INDEX, "the instance names no block");
        let biv = |k: GLuint, pname: GLenum| {
            let mut x: GLint = -9;
            glGetActiveUniformBlockiv(p, k, pname, &mut x);
            x
        };
        assert_eq!(biv(0, GL_UNIFORM_BLOCK_DATA_SIZE), 64);
        assert_eq!(biv(1, GL_UNIFORM_BLOCK_DATA_SIZE), 96);
        assert_eq!(
            (
                biv(0, GL_UNIFORM_BLOCK_REFERENCED_BY_VERTEX_SHADER),
                biv(0, GL_UNIFORM_BLOCK_REFERENCED_BY_FRAGMENT_SHADER)
            ),
            (1, 0)
        );
        assert_eq!(biv(1, GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS), 4);
        let mut name = [0 as core::ffi::c_char; 16];
        let mut len: GLsizei = 0;
        glGetActiveUniformBlockName(p, 1, 16, &mut len, name.as_mut_ptr());
        assert_eq!(len, 7);
        assert_eq!(iv(p, GL_ACTIVE_UNIFORMS), 5);
        let names = [c"Colours.f".as_ptr(), c"Xf.mvp".as_ptr(), c"Colours.f[0]".as_ptr(), c"col.tint".as_ptr()];
        let mut idx = [0u32; 4];
        glGetUniformIndices(p, 4, names.as_ptr(), idx.as_mut_ptr());
        assert_eq!(idx, [3, 0, 3, GL_INVALID_INDEX]);
        let members = [1u32, 2, 3, 4];
        let uiv = |pname: GLenum| {
            let mut out = [-9 as GLint; 4];
            glGetActiveUniformsiv(p, 4, members.as_ptr(), pname, out.as_mut_ptr());
            out
        };
        assert_eq!(uiv(GL_UNIFORM_OFFSET), [0, 16, 48, 80]);
        assert_eq!(uiv(GL_UNIFORM_ARRAY_STRIDE), [0, 0, 16, 0]);
        assert_eq!(uiv(GL_UNIFORM_MATRIX_STRIDE), [0, 16, 0, 0]);
        assert_eq!(uiv(GL_UNIFORM_IS_ROW_MAJOR), [0, 1, 0, 0]);
        assert_eq!(uiv(GL_UNIFORM_BLOCK_INDEX), [1; 4]);
        assert_eq!(uiv(GL_UNIFORM_SIZE), [1, 1, 2, 1]);
        assert_eq!(glGetUniformLocation(p, c"col.tint".as_ptr()), -1, "a block member has no location");
        assert_eq!(glGetUniformLocation(p, c"Colours.tint".as_ptr()), -1);
        assert_eq!(gl.error(), GL_NO_ERROR);

        /* Colours at binding 3 through a range; Xf at the default 0. */
        glUniformBlockBinding(p, 1, 3);
        assert_eq!(biv(1, GL_UNIFORM_BLOCK_BINDING), 3);
        let mut colours = [0.0f32; 24 + 4];
        colours[4..8].copy_from_slice(&[1.0, 2.0, 3.0, 4.0]); /* tint at byte 16 of the range */
        colours[8..10].copy_from_slice(&[5.0, 6.0]); /* rm row 0 */
        colours[12..14].copy_from_slice(&[7.0, 8.0]); /* rm row 1 */
        colours[16] = 9.0; /* f[0] */
        colours[20] = 10.0; /* f[1] */
        colours[24] = f32::from_bits(7); /* on: any non-zero word */
        let mut bufs = [0u32; 2];
        crate::gl::buffer::glGenBuffers(2, bufs.as_mut_ptr());
        crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[0]);
        crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 112, colours.as_ptr() as *const c_void, GL_STATIC_DRAW);
        crate::gl::es3::glBindBufferRange(GL_UNIFORM_BUFFER, 3, bufs[0], 16, 96);
        let mvp: [f32; 16] = core::array::from_fn(|k| k as f32 + 100.0);
        crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[1]);
        crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 64, mvp.as_ptr() as *const c_void, GL_STATIC_DRAW);
        crate::gl::es3::glBindBufferBase(GL_UNIFORM_BUFFER, 0, bufs[1]);
        let mut bound: GLint = 0;
        crate::gl::state::glGetIntegeri_v(GL_UNIFORM_BUFFER_BINDING, 3, &mut bound);
        assert_eq!(bound as u32, bufs[0]);
        let mut start: GLint64 = 0;
        crate::gl::state::glGetInteger64i_v(GL_UNIFORM_BUFFER_START, 3, &mut start);
        assert_eq!(start, 16);
        assert_eq!(gl.error(), GL_NO_ERROR);

        glUseProgram(p);
        static POS: [f32; 12] = [0.0; 12];
        crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        crate::gl::vertex::glEnableVertexAttribArray(0);
        crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let d = gl.draws().pop().expect("a draw");
        let prog = &gl.ctx().objs_ref().programs[obj_index(p)];
        let fs_ubos = &d.draw.fs_ubos[..usize::from(d.draw.num_fs_ubos)];
        let vs_ubos = &d.draw.vs_ubos[..usize::from(d.draw.num_vs_ubos)];
        let fsb = |n: &str| {
            row_as_drawn(&prog.rfs, &d.fs_uniforms, fs_ubos, n).iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>()
        };
        assert_eq!(fsb("col.tint"), [1.0, 2.0, 3.0, 4.0]);
        /* row-major rows (5, 6), (7, 8): columns (5, 7) and (6, 8) */
        assert_eq!(fsb("col.rm"), [5.0, 7.0, 6.0, 8.0]);
        assert_eq!(fsb("col.f"), [9.0, 10.0]);
        /* a bool is any non-zero word in the buffer; copied into the array
         * it is 0 / 1, as glUniform*i writes it */
        let on = row_as_drawn(&prog.rfs, &d.fs_uniforms, fs_ubos, "col.on")[0];
        if crate::shaderc::block_reads_in_place(&prog.rfs).is_some() {
            assert_eq!(on, 7, "read in place: the buffer's word");
        } else {
            assert_eq!(on, 1, "a bool is 0 / 1 in the block");
        }
        let vsb: Vec<f32> =
            row_as_drawn(&prog.rvs, &d.vs_uniforms, vs_ubos, "xf.mvp").iter().map(|b| f32::from_bits(*b)).collect();
        assert_eq!(vsb, mvp);
    }
}

/// An array of one element is still an array: glGetActiveUniform names
/// `float f[1]` `f[0]` (size 1), as it names `f[4]` `f[0]` (size 4), and
/// a struct member's `m[1]` is `s.m[0]`; a lone value keeps its name.
/// `array_len` is 1 for both `float f[1]` and `float g`, so the online
/// record carries which rows are declared arrays (`ShcBlocks::arrays`).
/// dEQP-GLES2 uniform_api.random 2 8 12 13 18 31 38 43 46 47 90 99 failed
/// "invalid non-built-in uniform name" on the Pi 4 and the i.MX8MP
/// (host: dEQP's own generator and getActiveUniforms check over all 100
/// seeds, 27 seeds carrying the shape before, 0 after).
///
/// Revert check: append "[0]" by `size > 1` alone in
/// `active_uniform_name` and the names below lose it.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[test]
fn an_array_of_one_element_is_named_as_an_array() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new("attribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
    let fs = CString::new(
        "precision mediump float;\n\
         struct S { vec2 m[1]; float k; };\n\
         uniform float f[1];\n\
         uniform float g;\n\
         uniform vec4 h[3];\n\
         uniform S s;\n\
         uniform sampler2D t[1];\n\
         void main() { gl_FragColor = vec4(f[0] + g + h[2].x + s.m[0].y + s.k) + texture2D(t[0], vec2(0.5)); }\n",
    )
    .unwrap();
    let shader = |ty: GLenum, text: &CString| {
        // SAFETY: plain GL calls on a handle this test owns.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{:?} did not compile", text);
            s
        }
    };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls on handles this test owns; every out pointer
    // has room for what is asked.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut n: GLint = -9;
        glGetProgramiv(p, GL_LINK_STATUS, &mut n);
        assert_eq!(n, 1);
        glGetProgramiv(p, GL_ACTIVE_UNIFORMS, &mut n);
        let mut got: Vec<(String, GLint)> = Vec::new();
        for i in 0..n as u32 {
            let mut buf = [0 as core::ffi::c_char; 32];
            let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
            glGetActiveUniform(p, i, 32, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
            let name = core::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
            assert_eq!(name.len() as GLsizei, len, "{name}");
            got.push((name, size));
        }
        got.sort();
        let want = [("f[0]", 1), ("g", 1), ("h[0]", 3), ("s.k", 1), ("s.m[0]", 1), ("t[0]", 1)];
        let want: Vec<(String, GLint)> = want.iter().map(|&(n, s)| (String::from(n), s)).collect();
        assert_eq!(got, want);
        /* a count past the end of an array of one: the element is set
         * and the rest ignored, not an error (is_array) */
        let loc = glGetUniformLocation(p, c"f".as_ptr());
        assert!(loc >= 0);
        glUseProgram(p);
        let two = [1.5f32, 2.5];
        glUniform1fv(loc, 2, two.as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
        let mut back = 0.0f32;
        glGetUniformfv(p, loc, &mut back);
        assert_eq!(back, 1.5);
        /* and a lone value still refuses one */
        glUniform1fv(glGetUniformLocation(p, c"g".as_ptr()), 2, two.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

/// A uniform no stage uses is not active (ES 3.0 2.12.6, #29062): it is
/// not counted, listed or measured, and its location is -1. One stage's
/// use makes a uniform active even when the other stage declares it and
/// does not use it. A use under an `#ifdef` that is not taken is no use:
/// three.js declares `modelMatrix`, `viewMatrix` and others in every
/// prefix and reads them only under such `#if`s, then sets every active
/// uniform at every draw. A struct is active as a whole when its
/// variable is used, and an array by its name.
///
/// Revert check: make every location entry active in
/// `build_locations` (`l.active = true`) and the count is 11, not 6,
/// the dead names have locations, and the longest name is the unused
/// one.
#[cfg(feature = "shaderc-online")]
#[test]
fn a_uniform_no_stage_uses_is_not_active() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new(
        "attribute vec4 a_pos;\n\
         uniform mat4 u_mvp;\n\
         uniform mat4 u_model;\n\
         uniform vec4 u_tint;\n\
         uniform float u_ifdef;\n\
         void main() {\n\
         #ifdef NOT_DEFINED\n\
         gl_Position = a_pos * u_ifdef;\n\
         #else\n\
         gl_Position = u_mvp * a_pos;\n\
         #endif\n\
         }\n",
    )
    .unwrap();
    let fs = CString::new(
        "precision mediump float;\n\
         struct L { vec3 c; float k; };\n\
         uniform vec4 u_tint;\n\
         uniform vec4 u_declared_but_never_read;\n\
         uniform L u_light;\n\
         uniform L u_off;\n\
         uniform vec2 u_arr[3];\n\
         uniform sampler2D u_tex;\n\
         void main() { gl_FragColor = u_tint + vec4(u_light.c, u_light.k) + vec4(u_arr[1], 0.0, 0.0)\n\
         + texture2D(u_tex, vec2(0.5)); }\n",
    )
    .unwrap();
    let shader = |ty: GLenum, text: &CString| {
        // SAFETY: plain GL calls on a handle this test owns.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{:?} did not compile", text);
            s
        }
    };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls on handles this test owns; every out pointer
    // has room for what is asked.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        let n = get_iv(p, GL_ACTIVE_UNIFORMS);
        let mut got: Vec<String> = Vec::new();
        for i in 0..n as u32 {
            let mut buf = [0 as core::ffi::c_char; 64];
            let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
            glGetActiveUniform(p, i, 64, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
            assert_eq!(gl.error(), GL_NO_ERROR, "index {i} of {n}");
            got.push(core::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
        }
        got.sort();
        assert_eq!(got, ["u_arr[0]", "u_light.c", "u_light.k", "u_mvp", "u_tex", "u_tint"]);
        /* the indices are dense: the one past the last is out of range */
        let mut buf = [0 as core::ffi::c_char; 8];
        let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
        glGetActiveUniform(p, n as u32, 8, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_VALUE);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORM_MAX_LENGTH), "u_light.c".len() as GLint + 1);
        for dead in ["u_model", "u_ifdef", "u_declared_but_never_read", "u_off.c", "u_off.k"] {
            assert_eq!(loc(p, dead), -1, "{dead} is not active");
        }
        for live in ["u_mvp", "u_tint", "u_light.c", "u_light.k", "u_arr", "u_arr[2]", "u_tex"] {
            assert!(loc(p, live) >= 0, "{live} is active");
        }
        glUseProgram(p);
        /* -1 is ignored, as for any name the program does not have */
        glUniform4f(loc(p, "u_model"), 1.0, 2.0, 3.0, 4.0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        /* the used sampler still takes its unit */
        glUniform1i(loc(p, "u_tex"), 3);
        let mut unit: GLint = -1;
        glGetUniformiv(p, loc(p, "u_tex"), &mut unit);
        assert_eq!((unit, gl.error()), (3, GL_NO_ERROR));
        /* u_tint: declared by both stages, used by the fragment stage only */
        glUniform4f(loc(p, "u_tint"), 0.5, 0.25, 0.125, 1.0);
        let mut tint = [0.0f32; 4];
        glGetUniformfv(p, loc(p, "u_tint"), tint.as_mut_ptr());
        assert_eq!((tint, gl.error()), ([0.5, 0.25, 0.125, 1.0], GL_NO_ERROR));
    }
}

/// An array of blocks (ES 3.0 2.12.6): one block per element, `B[k]`,
/// whose members are the same active uniforms, `B.m`, in the first
/// element's block; every element lists them; each element is still
/// filled from its own binding point. dEQP-GLES3 ubo's reference layout
/// is exactly this, and 717 of its cases failed "Invalid layout" while
/// the members were `B[k].m` (host run, 2026-09-24).
///
/// Revert check: name the members from `gl_block` again in
/// `reflect::block_table`, or drop the `first_instance` filter in
/// `block_members`, and the counts and names below fail.
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_array_of_blocks_shares_its_members() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new("#version 300 es\nin vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
    let fs = CString::new(
        "#version 300 es\nprecision highp float;\n\
         uniform Solo { vec4 s; };\n\
         layout(std140) uniform Pal { vec4 c; float w; float one[1]; } pal[3];\n\
         layout(location = 0) out vec4 o;\n\
         void main() { o = s + pal[0].c + pal[1].c * pal[2].w; }\n",
    )
    .unwrap();
    let shader = |ty: GLenum, text: &CString| {
        // SAFETY: plain GL calls on a handle this test owns.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{:?} did not compile", text);
            s
        }
    };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls on handles this test owns; every out pointer
    // has room for what is asked.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let iv = |pname: GLenum| {
            let mut x: GLint = -9;
            glGetProgramiv(p, pname, &mut x);
            x
        };
        assert_eq!(iv(GL_LINK_STATUS), 1);
        assert_eq!(iv(GL_ACTIVE_UNIFORM_BLOCKS), 4, "Solo, Pal[0], Pal[1], Pal[2]");
        assert_eq!(iv(GL_ACTIVE_UNIFORMS), 4, "s, Pal.c, Pal.w, Pal.one[0]: once, not once per element");
        assert_eq!(glGetUniformBlockIndex(p, c"Pal[1]".as_ptr()), 2);
        assert_eq!(glGetUniformBlockIndex(p, c"Pal".as_ptr()), 1, "the name alone is element 0");
        let mut idx = [0u32; 3];
        let names = [c"Pal.c".as_ptr(), c"Pal.w".as_ptr(), c"Pal[1].c".as_ptr()];
        glGetUniformIndices(p, 3, names.as_ptr(), idx.as_mut_ptr());
        assert_eq!(idx, [1, 2, GL_INVALID_INDEX]);
        let mut buf = [0 as core::ffi::c_char; 16];
        let (mut len, mut size, mut ty): (GLsizei, GLint, GLenum) = (0, 0, 0);
        glGetActiveUniform(p, 2, 16, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
        assert_eq!(core::ffi::CStr::from_ptr(buf.as_ptr()).to_bytes(), b"Pal.w");
        /* An array of one element is still an array: `Pal.one[0]`, size
         * 1 (dEQP-GLES3 ubo.random). Revert check: name it by
         * `array_size > 1` alone in `block_member_name`. */
        glGetActiveUniform(p, 3, 16, &mut len, &mut size, &mut ty, buf.as_mut_ptr());
        assert_eq!((core::ffi::CStr::from_ptr(buf.as_ptr()).to_bytes(), size), (&b"Pal.one[0]"[..], 1));
        let members = [1u32, 2];
        let mut blk = [-9 as GLint; 2];
        glGetActiveUniformsiv(p, 2, members.as_ptr(), GL_UNIFORM_BLOCK_INDEX, blk.as_mut_ptr());
        assert_eq!(blk, [1, 1], "the first element's block");
        let mut off = [-9 as GLint; 2];
        glGetActiveUniformsiv(p, 2, members.as_ptr(), GL_UNIFORM_OFFSET, off.as_mut_ptr());
        assert_eq!(off, [0, 16]);
        for k in 1..4u32 {
            let mut n: GLint = -9;
            glGetActiveUniformBlockiv(p, k, GL_UNIFORM_BLOCK_ACTIVE_UNIFORMS, &mut n);
            assert_eq!(n, 3);
            let mut ix = [-9 as GLint; 3];
            glGetActiveUniformBlockiv(p, k, GL_UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES, ix.as_mut_ptr());
            assert_eq!(ix, [1, 2, 3], "Pal[{}] lists the shared members", k - 1);
        }
        assert_eq!(gl.error(), GL_NO_ERROR);

        /* each element from its own binding point */
        let mut bufs = [0u32; 3];
        crate::gl::buffer::glGenBuffers(3, bufs.as_mut_ptr());
        for k in 0..3u32 {
            let data: [f32; 8] = core::array::from_fn(|i| (10 * k + i as u32) as f32);
            crate::gl::buffer::glBindBuffer(GL_UNIFORM_BUFFER, bufs[k as usize]);
            crate::gl::buffer::glBufferData(GL_UNIFORM_BUFFER, 32, data.as_ptr() as *const c_void, GL_STATIC_DRAW);
            crate::gl::es3::glBindBufferBase(GL_UNIFORM_BUFFER, 5 + k, bufs[k as usize]);
            glUniformBlockBinding(p, 1 + k, 5 + k);
        }
        glUseProgram(p);
        static POS: [f32; 12] = [0.0; 12];
        crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
        crate::gl::vertex::glEnableVertexAttribArray(0);
        crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
        assert_eq!(gl.error(), GL_NO_ERROR);
        let d = gl.draws().pop().expect("a draw");
        let prog = &gl.ctx().objs_ref().programs[obj_index(p)];
        let fs_ubos = &d.draw.fs_ubos[..usize::from(d.draw.num_fs_ubos)];
        let fsb = |n: &str| {
            row_as_drawn(&prog.rfs, &d.fs_uniforms, fs_ubos, n).iter().map(|b| f32::from_bits(*b)).collect::<Vec<_>>()
        };
        assert_eq!(fsb("pal[1].c"), [10.0, 11.0, 12.0, 13.0]);
        assert_eq!(fsb("pal[2].w"), [24.0]);
    }
}

/// dEQP-GLES2 shaders.struct.uniform.nested_struct_array (and the loop
/// variant) through the GL core, as dEQP drives it: every leaf set by
/// glGetUniformLocation + glUniform*, `s[k].b[j].b` as ONE location with
/// count 2, then a draw. The recorded fragment block is fed to the front
/// end's own IR (the evaluator), whose colour must be the case's. Failed
/// on the AM62P Zephyr run (2026-09-24); this pins everything above the
/// PowerVR back end. HOST-ONLY.
#[cfg(feature = "shaderc-online")]
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali refuses a gl_FragColor lane other than the varying's own lane or a constant (not lowered yet)"
)]
fn nested_struct_array_uniforms_reach_the_shader_as_deqp_sets_them() {
    use crate::shaderc::online::{arena::Arena, eval, lower};
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let decl = "precision mediump float;\nuniform int ui_zero; uniform int ui_one; uniform int ui_two;\n\
                struct T { mediump float a; mediump vec2 b[2]; };\n\
                struct S { mediump float a; T b[3]; int c; };\nuniform S s[2];\nuniform mediump float uf_sixth;\n";
    let bodies = [
        /* nested_struct_array */
        "mediump float r = (s[0].b[1].b[0].x + s[1].b[2].b[1].y) * s[0].b[0].a;\n\
         mediump float g = s[1].b[0].b[0].y * s[0].b[2].a * s[1].b[2].a;\n\
         mediump float b = (s[0].b[2].b[1].y + s[0].b[1].b[0].y + s[1].a) * s[0].b[1].a;\n\
         mediump float a = float(s[0].c) + s[1].b[2].a - s[1].b[1].a;\n\
         gl_FragColor = vec4(r, g, b, a);",
        /* nested_struct_array_dynamic_index */
        "mediump float r = (s[0].b[ui_one].b[ui_one-1].x + s[ui_one].b[ui_two].b[ui_zero+1].y) * s[0].b[0].a;\n\
         mediump float g = s[ui_two-1].b[ui_two-2].b[ui_zero].y * s[0].b[ui_two].a * s[ui_one].b[2].a;\n\
         mediump float b = (s[0].b[ui_zero+2].b[1].y + s[0].b[ui_one].b[ui_zero].y + s[ui_one].a) * s[0].b[ui_two-ui_one].a;\n\
         mediump float a = float(s[0].c) + s[ui_one].b[2].a - s[ui_one].b[1].a;\n\
         gl_FragColor = vec4(r, g, b, a);",
        /* loop_nested_struct_array */
        "mediump float r = 0.0; mediump float g = 0.0; mediump float b = 0.0; mediump float a = 1.0;\n\
         for (int i = 0; i < 2; i++) { for (int j = 0; j < 3; j++) {\n\
         r += s[0].b[j].b[i].y; g += s[i].b[j].b[0].x; b += s[i].b[j].b[1].x; a *= s[i].b[j].a; } }\n\
         gl_FragColor = vec4(r*uf_sixth, g*uf_sixth, b*uf_sixth, a);",
    ];
    let (x, y, z, w) = (0.1f32, 0.3f32, 0.6f32, 0.9f32);
    /* the values, as dEQP's set-up body gives them: s[k].b[j].b as pairs */
    let pairs: [[[f32; 4]; 3]; 2] =
        [[[x, y, z, w], [z, w, x, y], [x, z, y, w]], [[x, x, y, y], [z, z, w, w], [y, x, w, z]]];
    let ta = [[0.5f32, 1.0 / 3.0, 0.25], [2.0, 3.0, 4.0]];
    let expect = [
        [(z + z) * 0.5, x * 0.25 * 4.0, (w + w + w) * (1.0 / 3.0), 0.0 + 4.0 - 3.0],
        [(z + z) * 0.5, x * 0.25 * 4.0, (w + w + w) * (1.0 / 3.0), 0.0 + 4.0 - 3.0],
        {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 1.0f32);
            for i in 0..2 {
                for j in 0..3 {
                    r += pairs[0][j][i * 2 + 1];
                    g += pairs[i][j][0];
                    b += pairs[i][j][2];
                    a *= ta[i][j];
                }
            }
            [r / 6.0, g / 6.0, b / 6.0, a]
        },
    ];
    let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
    for (body, want) in bodies.iter().zip(expect) {
        let fs_src = std::format!("{decl}void main (void) {{\n{body}\n}}\n");
        let fs = CString::new(fs_src.clone()).unwrap();
        // SAFETY: plain GL calls on handles this test owns; every pointer
        // is valid for what is read or written.
        unsafe {
            let sh = |ty: GLenum, t: &CString| {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                s
            };
            let p = glCreateProgram();
            glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
            glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
            glUseProgram(p);
            /* a name the program does not use is location -1, which
             * glUniform* ignores, as dEQP's set-up relies on */
            let loc = |n: &str| {
                let c = CString::new(n).unwrap();
                glGetUniformLocation(p, c.as_ptr())
            };
            let check = |what: &str| assert_eq!(gl.error(), GL_NO_ERROR, "{what}\n{fs_src}");
            glUniform1i(loc("ui_zero"), 0);
            glUniform1i(loc("ui_one"), 1);
            glUniform1i(loc("ui_two"), 2);
            glUniform1f(loc("uf_sixth"), 1.0 / 6.0);
            check("the scalars");
            for k in 0..2 {
                glUniform1f(loc(&std::format!("s[{k}].a")), if k == 0 { x } else { w });
                check(&std::format!("s[{k}].a"));
                glUniform1i(loc(&std::format!("s[{k}].c")), k as GLint);
                check(&std::format!("s[{k}].c"));
                for j in 0..3 {
                    glUniform1f(loc(&std::format!("s[{k}].b[{j}].a")), ta[k][j]);
                    check(&std::format!("s[{k}].b[{j}].a"));
                    glUniform2fv(loc(&std::format!("s[{k}].b[{j}].b")), 2, pairs[k][j].as_ptr());
                    check(&std::format!("s[{k}].b[{j}].b, count 2"));
                }
            }
            static POS: [f32; 12] = [0.0; 12];
            crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            crate::gl::vertex::glEnableVertexAttribArray(0);
            crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let d = gl.draws().pop().expect("a draw");
            let mut buf = std::vec![0u8; 4 << 20];
            let a = Arena::new(&mut buf);
            let l = lower::compile_to_ir(&a, crate::shaderc::online::sema::Stage::Fragment, &fs_src)
                .unwrap_or_else(|e| panic!("refused: {}", e.msg));
            let out = eval::run(&l.module, &eval::Inputs { io: &[], uniforms: &d.fs_uniforms }).expect("runs");
            let got = out.output_f32(crate::shaderc::online::ir::IoSlot::FragColor(0)).expect("colour");
            for c in 0..4 {
                assert!((got[c] - want[c]).abs() < 1e-5, "{body}\n got {got:?}\nwant {want:?}");
            }
            glDeleteProgram(p);
        }
    }
}

/// dEQP-GLES2 uniform_api.value.assigned.by_pointer.render.
/// {struct_in_array,array_in_struct}.sampler2D_samplerCube_both through
/// the GL core, as dEQP drives it: every sampler leaf of a struct array
/// (and of arrays inside a struct) set by glGetUniformLocation +
/// glUniform1iv to its own unit, then a draw. Both failed on the i.MX8MP
/// Zephyr run (2026-09-24). Here: every leaf has a location, the setter
/// takes it, and the draw binds one texture per leaf on the unit it was
/// given -- a 2D texture for a sampler2D, a cube map for a samplerCube.
/// HOST-ONLY.
#[cfg(feature = "shaderc-online")]
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali refuses a texture coordinate other than a vec2 varying or two constants (not lowered yet)"
)]
fn sampler_leaves_of_struct_arrays_reach_the_draw_on_their_units() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
    /* (declaration, the leaves: name, is a cube map) */
    let cases: [(&str, std::vec::Vec<(std::string::String, bool)>); 2] = [
        (
            "struct S { mediump sampler2D m0; mediump samplerCube m1; };\nuniform S u_var[3];\n",
            (0..3).flat_map(|k| [(std::format!("u_var[{k}].m0"), false), (std::format!("u_var[{k}].m1"), true)]).collect(),
        ),
        (
            "struct S { mediump sampler2D m0; mediump samplerCube m1; mediump sampler2D m2[3]; mediump samplerCube m3[3]; };\n\
             uniform S u_var;\n",
            [("u_var.m0".to_string(), false), ("u_var.m1".to_string(), true)]
                .into_iter()
                .chain((0..3).map(|j| (std::format!("u_var.m2[{j}]"), false)))
                .chain((0..3).map(|j| (std::format!("u_var.m3[{j}]"), true)))
                .collect(),
        ),
    ];
    for (decl, leaves) in &cases {
        let mut body = std::string::String::from("    mediump vec4 c = vec4(0.0);\n");
        for (name, cube) in leaves {
            if *cube {
                body += &std::format!("    c += textureCube({name}, vec3(0.5, 0.5, 0.5));\n");
            } else {
                body += &std::format!("    c += texture2D({name}, vec2(0.5, 0.5));\n");
            }
        }
        let fs_src =
            std::format!("precision mediump float;\n{decl}void main (void) {{\n{body}    gl_FragColor = c;\n}}\n");
        let fs = CString::new(fs_src.clone()).unwrap();
        let mut names: std::vec::Vec<GLuint> = std::vec::Vec::new();
        // SAFETY: plain GL calls on handles this test owns; every pointer
        // is valid for what is read or written.
        unsafe {
            let sh = |ty: GLenum, t: &CString| {
                let s = glCreateShader(ty);
                let p: [*const core::ffi::c_char; 1] = [t.as_ptr()];
                glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
                glCompileShader(s);
                s
            };
            let p = glCreateProgram();
            glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
            glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
            glUseProgram(p);
            /* leaf i: unit 2 + i, with a texture of its kind bound there */
            for (i, (name, cube)) in leaves.iter().enumerate() {
                let unit = 2 + i as GLint;
                let c = CString::new(name.as_str()).unwrap();
                let loc = glGetUniformLocation(p, c.as_ptr());
                assert!(loc >= 0, "{name} has no location\n{fs_src}");
                glUniform1iv(loc, 1, &unit);
                assert_eq!(gl.error(), GL_NO_ERROR, "{name}");
                crate::gl::texture::glActiveTexture(GL_TEXTURE0 + unit as GLenum);
                let mut t: GLuint = 0;
                crate::gl::texture::glGenTextures(1, &mut t);
                let texels = [0u8; 4 * 4 * 4];
                if *cube {
                    crate::gl::texture::glBindTexture(GL_TEXTURE_CUBE_MAP, t);
                    for f in 0..6 {
                        crate::gl::texture::glTexImage2D(
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                            0,
                            GL_RGBA as GLint,
                            4,
                            4,
                            0,
                            GL_RGBA,
                            GL_UNSIGNED_BYTE,
                            texels.as_ptr() as *const c_void,
                        );
                    }
                } else {
                    crate::gl::texture::glBindTexture(GL_TEXTURE_2D, t);
                    crate::gl::texture::glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA as GLint,
                        4,
                        4,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        texels.as_ptr() as *const c_void,
                    );
                }
                names.push(t);
            }
            assert_eq!(gl.error(), GL_NO_ERROR);
            static POS: [f32; 12] = [0.0; 12];
            crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
            crate::gl::vertex::glEnableVertexAttribArray(0);
            crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(gl.error(), GL_NO_ERROR);
            let d = gl.draws().pop().expect("a draw").draw;
            assert_eq!(usize::from(d.num_textures), leaves.len(), "one binding per leaf\n{fs_src}");
            /* `GlesTextureBind::unit` is the shader's sampler BINDING (the
             * descriptor the code reads), not the GL unit: leaf `name` is
             * the row of that name, or element j of the row `name[j]`
             * belongs to, at the row's binding + j. */
            let pr = &gl.ctx().objs().programs[obj_index(p)];
            let rows: std::vec::Vec<(std::string::String, u8, u16)> = pr
                .rfs
                .uniform_table()
                .iter()
                .filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK)
                .map(|u| (core::str::from_utf8(util::name_bytes(&u.name)).unwrap().to_string(), u.binding, u.array_len))
                .collect();
            let mut copies: std::vec::Vec<u64> = std::vec::Vec::new();
            for (i, (name, cube)) in leaves.iter().enumerate() {
                let binding = rows.iter().find(|r| r.0 == *name).map(|r| r.1).or_else(|| {
                    let (base, j) = name.rsplit_once('[')?;
                    let j: u8 = j.trim_end_matches(']').parse().ok()?;
                    rows.iter().find(|r| r.0 == base && u16::from(j) < r.2).map(|r| r.1 + j)
                });
                let binding = binding.unwrap_or_else(|| panic!("{name}: no sampler row among {rows:?}"));
                let want = gl.ctx().objs().textures[names[i] as usize].mem.gpu;
                let bound: std::vec::Vec<_> =
                    d.textures[..usize::from(d.num_textures)].iter().filter(|t| t.unit == binding).collect();
                assert_eq!(bound.len(), 1, "{name}: bound once on binding {binding}");
                /* a cube leaf of a native-cube program (the PowerVR's
                 * default since step C) is bound as the TPU's twiddled
                 * copy of that texture (gl::native_cube), whose address
                 * is the copy's; the copies of different leaves differ */
                if *cube && bound[0].type_ == crate::backend::GLES_TEXTYPE_CUBE_TWIDDLED_PROBE {
                    copies.push(bound[0].base_gpu);
                } else {
                    assert_eq!(bound[0].base_gpu, want, "{name}: the texture on binding {binding}");
                }
                assert_eq!(bound[0].layers, if *cube { 6 } else { 1 }, "{name}: its kind");
            }
            let distinct: std::collections::BTreeSet<u64> = copies.iter().copied().collect();
            assert_eq!(distinct.len(), copies.len(), "one copy per cube leaf: {copies:x?}");
            glDeleteProgram(p);
            crate::gl::texture::glDeleteTextures(names.len() as GLsizei, names.as_ptr());
        }
    }
}

/// The signed integer setter does not load a uint uniform (ES 3.0
/// 2.12.6; dEQP-GLES3 negative_api.shader.uniformi[v]_incompatible_type),
/// while the unsigned one no longer loads an int uniform of a GLSL ES
/// 3.00 program (negative_api.shader.uniformui[v]_incompatible_type; the
/// ES 1.00 deviation Qt's RHI relies on is tests/es3_negapi_uniform.rs).
#[cfg(feature = "shaderc-online")]
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_int_setter_does_not_load_a_uint_uniform() {
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let vs = CString::new("#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
    let fs = CString::new(
        "#version 300 es\nprecision highp float;\nuniform uvec4 u;\nuniform ivec4 i;\n\
         layout(location = 0) out vec4 o;\nvoid main() { o = vec4(u) + vec4(i); }\n",
    )
    .unwrap();
    // SAFETY: plain GL calls on handles this test owns.
    unsafe {
        let sh = |t: GLenum, s: &CString| {
            let h = glCreateShader(t);
            let ptrs: [*const core::ffi::c_char; 1] = [s.as_ptr()];
            glShaderSource(h, 1, ptrs.as_ptr(), core::ptr::null());
            glCompileShader(h);
            h
        };
        let p = glCreateProgram();
        glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
        glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
        glLinkProgram(p);
        glUseProgram(p);
        let (lu, li) = (glGetUniformLocation(p, c"u".as_ptr()), glGetUniformLocation(p, c"i".as_ptr()));
        assert!(lu >= 0 && li >= 0);
        let v = [1i32; 4];
        glUniform4iv(lu, 1, v.as_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "int setter on a uint uniform");
        glUniform4uiv(lu, 1, v.as_ptr() as *const GLuint);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glUniform4uiv(li, 1, v.as_ptr() as *const GLuint);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "uint setter on an int uniform of an ES 3.00 program");
        glUniform4iv(li, 1, v.as_ptr());
        assert_eq!(gl.error(), GL_NO_ERROR);
    }
}

/// dEQP-GLES2 shaders.indexing.uniform_array, every type and read access,
/// through the GL core as dEQP drives it: `u_arr` set by ONE
/// glUniform*fv of 4 elements at the location of "u_arr", the ints by
/// glUniform1i, a draw, and the front end's IR evaluated on the recorded
/// block. The i.MX8MP Zephyr run (99fc5c9d) fails the dynamic, dynamic
/// loop and static loop reads (24) and passes the static one; this pins
/// that everything above the back end is right for all four, so those
/// failures are below it. HOST-ONLY.
#[cfg(feature = "shaderc-online")]
#[test]
#[cfg_attr(
    feature = "gpu-mali",
    ignore = "Mali refuses a uniform read at a run-time index of this form (not lowered yet)"
)]
fn uniform_array_reads_reach_the_shader_as_deqp_sets_them() {
    use crate::shaderc::online::{arena::Arena, eval, lower};
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }
    let gl = TestGl::new(16, 16);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };
    let reads = [
        ("static", "res += u_arr[0]; res += u_arr[1]; res += u_arr[2]; res += u_arr[3];"),
        ("dynamic", "res += u_arr[ui_zero]; res += u_arr[ui_one]; res += u_arr[ui_two]; res += u_arr[ui_three];"),
        ("static_loop", "for (int i = 0; i < 4; i++) res += u_arr[i];"),
        ("dynamic_loop", "for (int i = 0; i < ui_four; i++) res += u_arr[i];"),
    ];
    let vs = CString::new("attribute vec4 p;\nvoid main() { gl_Position = p; }\n").unwrap();
    let base = [0.25f32, 0.5, 0.75, 1.0];
    for (n, ty) in [(1usize, "float"), (2, "vec2"), (3, "vec3"), (4, "vec4")] {
        let pad = ["", ", 0.0, 0.0, 1.0", ", 0.0, 1.0", ", 1.0", ""][n];
        for (what, read) in reads {
            let fs_src = std::format!(
                "precision mediump float;\nuniform mediump int ui_zero, ui_one, ui_two, ui_three, ui_four;\n\
                 uniform mediump {ty} u_arr[4];\n\
                 void main() {{ mediump {ty} res = {ty}(0.0); {read} gl_FragColor = vec4(res{pad}); }}\n"
            );
            let fs = CString::new(fs_src.clone()).unwrap();
            /* element k is base[..n] * 2^-k, as dEQP's halving */
            let mut vals = std::vec![0f32; 4 * n];
            for k in 0..4 {
                for c in 0..n {
                    vals[k * n + c] = base[c] / (1 << k) as f32;
                }
            }
            let mut want = [0f32, 0.0, 0.0, 1.0];
            for c in 0..n {
                want[c] = (0..4).map(|k| vals[k * n + c]).sum();
            }
            // SAFETY: plain GL calls on handles this test owns; every
            // pointer is valid for what is read.
            unsafe {
                let sh = |t: GLenum, s: &CString| {
                    let h = glCreateShader(t);
                    let p: [*const core::ffi::c_char; 1] = [s.as_ptr()];
                    glShaderSource(h, 1, p.as_ptr(), core::ptr::null());
                    glCompileShader(h);
                    h
                };
                let p = glCreateProgram();
                glAttachShader(p, sh(GL_VERTEX_SHADER, &vs));
                glAttachShader(p, sh(GL_FRAGMENT_SHADER, &fs));
                glLinkProgram(p);
                let mut ok: GLint = 0;
                glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
                assert_eq!(ok, 1, "{fs_src}\n{}", info_log(p));
                glUseProgram(p);
                let loc = |s: &str| {
                    let c = CString::new(s).unwrap();
                    glGetUniformLocation(p, c.as_ptr())
                };
                for (i, u) in ["ui_zero", "ui_one", "ui_two", "ui_three", "ui_four"].iter().enumerate() {
                    glUniform1i(loc(u), if i == 4 { 4 } else { i as GLint });
                }
                let l = loc("u_arr");
                assert!(l >= 0, "{ty} {what}: u_arr has no location");
                match n {
                    1 => glUniform1fv(l, 4, vals.as_ptr()),
                    2 => glUniform2fv(l, 4, vals.as_ptr()),
                    3 => glUniform3fv(l, 4, vals.as_ptr()),
                    _ => glUniform4fv(l, 4, vals.as_ptr()),
                }
                assert_eq!(gl.error(), GL_NO_ERROR, "{ty} {what}");
                static POS: [f32; 12] = [0.0; 12];
                crate::gl::vertex::glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, POS.as_ptr() as *const c_void);
                crate::gl::vertex::glEnableVertexAttribArray(0);
                crate::gl::draw::glDrawArrays(GL_TRIANGLES, 0, 3);
                assert_eq!(gl.error(), GL_NO_ERROR);
                let d = gl.draws().pop().expect("a draw");
                let mut buf = std::vec![0u8; 4 << 20];
                let a = Arena::new(&mut buf);
                let lw = lower::compile_to_ir(&a, crate::shaderc::online::sema::Stage::Fragment, &fs_src)
                    .unwrap_or_else(|e| panic!("refused: {}", e.msg));
                let out = eval::run(&lw.module, &eval::Inputs { io: &[], uniforms: &d.fs_uniforms }).expect("runs");
                let got = out.output_f32(crate::shaderc::online::ir::IoSlot::FragColor(0)).expect("colour");
                for c in 0..4 {
                    assert!((got[c] - want[c]).abs() < 1e-5, "{ty} {what}: got {got:?} want {want:?}");
                }
                glDeleteProgram(p);
            }
        }
    }
}

/// Deleting programs and shaders gives the compiler's keep region back.
///
/// The in-process compiler keeps every compiled shader in a bounded
/// region (`store::KEEP_BYTES`, 512 KiB of `.bss`) because a `ShcShader`
/// the GL core holds points straight into it. Until 2026-09-23 nothing
/// ever gave it back: an application that creates, links and deletes
/// programs -- a UI as pages come and go, or dEQP, one program per case --
/// walked up to the ceiling in about 192 cycles and then could not
/// compile at all (`Abi(OutOfMemory { left: 0 })`).
///
/// Now the GL core holds a reference for each copy it keeps (the shader
/// object's, the program's snapshot at link) and the last release frees
/// the shader. Pinned here, through the GL entry points an application
/// calls:
///
/// * 1,000 create / compile / link / delete cycles of distinct programs,
///   five times the old ceiling, each returning the region to exactly
///   where it was;
/// * a program outlives the shader objects it was linked from (deleted
///   right after the link, as Qt does) and frees them when it goes;
/// * a relink of the same shaders, and a recompile of the same text, cost
///   nothing.
///
/// Checked: removing the `release_shader` calls from `destroy_program`
/// fails the first cycle's equality, removing the one in `destroy_shader`
/// does too, and removing the one in `glCompileShader` fails the first
/// recompile.
/* The region belongs to the in-process compiler, so this says nothing in
 * a build without one; and the PowerVR code generator does not build a
 * fragment shader that reads nothing yet everywhere, so the GC7000 is the
 * build where a whole program compiles. */
#[cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
#[test]
fn deleting_programs_and_shaders_gives_the_compilers_region_back() {
    use crate::shaderc::online::store::keep_in_use;

    /* The host build's back end is the offline table; an application on a
     * no-table image gets the in-process compiler, and that is the one
     * with a region. Restored on the way out INCLUDING through a panic --
     * a test that left the global pointing at another back end would make
     * the next test fail for a reason nothing in it explains. */
    struct BackEnd(*const crate::shaderc::ShcBackend);
    impl Drop for BackEnd {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { crate::shaderc::g_shaderc = self.0 };
        }
    }

    let gl = TestGl::new(64, 64);
    // SAFETY: the guard serialises the suite; the restorer puts it back.
    let _be = BackEnd(unsafe { crate::shaderc::g_shaderc });
    // SAFETY: as above; a static table pointer.
    unsafe { crate::shaderc::g_shaderc = &crate::shaderc::online::SHC_ONLINE };

    let vs = CString::new("#version 100\nattribute vec4 a_pos;\nvoid main() { gl_Position = a_pos; }\n").unwrap();
    let fs_text = |i: u32| {
        CString::new(std::format!(
            "#version 100\nprecision mediump float;\nvoid main() {{ gl_FragColor = vec4({i}.0/1000.0, 0.0, 0.0, 1.0); }}\n"
        ))
        .unwrap()
    };
    /* One shader object, compiled; its handle. */
    let shader = |ty: GLenum, text: &CString| {
        // SAFETY: plain GL calls on a handle this test owns.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const core::ffi::c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            crate::gl::shader::glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{:?} did not compile", text);
            s
        }
    };
    let program = |v: GLuint, f: GLuint| {
        // SAFETY: plain GL calls on handles this test owns.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut lk: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut lk);
            assert_eq!(lk, 1, "program did not link");
            p
        }
    };

    let before = keep_in_use();
    for i in 0..1_000u32 {
        let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(i)));
        let p = program(v, f);
        assert!(keep_in_use() > before, "cycle {i}: the shaders are held");
        // SAFETY: plain GL calls on handles this test owns.
        unsafe {
            glDeleteProgram(p);
            crate::gl::shader::glDeleteShader(v);
            crate::gl::shader::glDeleteShader(f);
        }
        assert_eq!(keep_in_use(), before, "cycle {i}: the region is back where it started");
    }

    /* The program outlives the shader objects it was linked from. */
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(5000)));
    let p = program(v, f);
    let held = keep_in_use();
    // SAFETY: plain GL calls on handles this test owns.
    unsafe {
        crate::gl::shader::glDeleteShader(v);
        crate::gl::shader::glDeleteShader(f);
    }
    /* Deleting an attached shader only flags it (ES 2.0 2.10.3). Detach
     * them, so the shader objects really go and only the program's
     * snapshot is left. */
    // SAFETY: as above.
    unsafe {
        glDetachShader(p, v);
        glDetachShader(p, f);
    }
    assert_eq!(keep_in_use(), held, "the program still holds both shaders");
    let rfs = gl.ctx().objs_ref().programs[obj_index(p)].rfs;
    assert_eq!(crate::shaderc::online::backend::holders(&rfs), Some(1), "and is their only holder");

    /* A relink of the same shaders and a recompile of the same text cost
     * nothing: the second is the cache's answer, not a second copy. */
    let (v2, f2) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs_text(5000)));
    assert_eq!(keep_in_use(), held, "a recompile of text the program holds is a cache hit");
    // SAFETY: as above.
    unsafe {
        glAttachShader(p, v2);
        glAttachShader(p, f2);
        for _ in 0..8 {
            glLinkProgram(p);
        }
    }
    assert_eq!(keep_in_use(), held, "relinks cost nothing");
    assert_eq!(crate::shaderc::online::backend::holders(&rfs), Some(2), "the object and the program");
    // SAFETY: as above.
    unsafe {
        glDeleteProgram(p);
        crate::gl::shader::glDeleteShader(v2);
        crate::gl::shader::glDeleteShader(f2);
    }
    assert_eq!(keep_in_use(), before, "and it all goes when the last holder does");

    /* A shader object compiled again lets go of what it compiled before:
     * after each recompile the region holds exactly the new shader.
     * (Its own size, not the first one's: two texts of one length need
     * not compile to one size -- after the merge with 63b50b3
     * `6001.0/1000.0` took a granule more than `6000.0/1000.0`.) */
    let s = shader(GL_FRAGMENT_SHADER, &fs_text(6000));
    let held = |gl: &TestGl| gl.ctx().objs_ref().shaders[obj_index(s)].compiled_shader;
    for i in 6001..6100 {
        let t = fs_text(i);
        // SAFETY: as above.
        unsafe {
            let tp: [*const core::ffi::c_char; 1] = [t.as_ptr()];
            glShaderSource(s, 1, tp.as_ptr(), core::ptr::null());
            glCompileShader(s);
        }
        let now = held(&gl);
        assert_eq!(crate::shaderc::online::backend::holders(&now), Some(1), "recompile {i}: the object holds it");
        let own = crate::shaderc::online::backend::owned_bytes(&now).expect("a live record");
        assert_eq!(keep_in_use(), before + own, "recompile {i} holds one shader, not two");
    }
    // SAFETY: as above.
    unsafe { crate::gl::shader::glDeleteShader(s) };
    assert_eq!(keep_in_use(), before);
}
