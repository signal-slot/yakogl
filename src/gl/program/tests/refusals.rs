// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! refusals on the console (refusal.rs, #25312) A back end that cannot build a valid shader or program answers with an errno other than -EINVAL; its info log need not say "refused". The fake back end below answers by a word in the source..

use super::*;

/// The link the fake back end gives: 0, a refusal or a link error.
static FAKE_LINK_RC: AtomicI32 = AtomicI32::new(0);
const FAKE_LINK_REFUSAL: &str =
    "online shaderc: a Mali link whose stages place a varying at different offsets is not lowered yet ('f')";
const FAKE_LINK_ERROR: &str = "online shaderc: fragment varying 'f' is not written by the vertex shader";
const FAKE_COMPILE_REFUSAL: &str =
    "online shaderc: cannot compile this fragment shader yet: a widget\nis not implemented";
const FAKE_COMPILE_ERROR: &str = "0:1: 'widget' : syntax error";

unsafe extern "C" fn fake_refusing_compile(
    _stage: u32,
    glsl: *const c_char,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    use core::fmt::Write as _;
    // SAFETY: the caller passes a NUL-terminated source, a writable out and log.
    let (src, mut w) = unsafe { (util::cstr_bytes(glsl), util::CStrWriter::new(log, log_sz)) };
    let has = |k: &[u8]| src.windows(k.len()).any(|x| x == k);
    if has(b"REFUSE") {
        let _ = w.write_str(FAKE_COMPILE_REFUSAL);
        return -util::ENOTSUP;
    }
    if has(b"WRONG") {
        let _ = w.write_str(FAKE_COMPILE_ERROR);
        return -util::EINVAL;
    }
    // SAFETY: as above.
    unsafe { *out = ShcShader::ZERO };
    0
}

unsafe extern "C" fn fake_refusing_link(
    _vs: *const ShcShader,
    _fs: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    use core::fmt::Write as _;
    let rc = FAKE_LINK_RC.load(Ordering::Relaxed);
    // SAFETY: the caller passes a log of log_sz bytes.
    let mut w = unsafe { util::CStrWriter::new(log, log_sz) };
    if rc == -util::ENOTSUP {
        let _ = w.write_str(FAKE_LINK_REFUSAL);
    } else if rc != 0 {
        let _ = w.write_str(FAKE_LINK_ERROR);
    }
    rc
}

static FAKE_REFUSING: shaderc::ShcBackend = shaderc::ShcBackend {
    compile: Some(fake_refusing_compile),
    link: Some(fake_refusing_link),
    blend_variant: None,
    compile_vs_linked: None,
    lod_sensitivity: None,
    sampler_variant: None,
    vertex_variant: None,
};

/// Runs `f` with the fake refusing back end in place.
fn with_refusing_backend<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(*const shaderc::ShcBackend);
    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: restoring what was saved, under the suite's guard.
            unsafe { shaderc::g_shaderc = self.0 };
        }
    }
    // SAFETY: TestGl serialises the tests; Restore puts the back end back.
    let _r = Restore(unsafe { shaderc::g_shaderc });
    // SAFETY: as above; a static table.
    unsafe { shaderc::g_shaderc = &FAKE_REFUSING };
    f()
}

fn fake_shader(ty: GLenum, src: &str) -> GLuint {
    // SAFETY: plain GL calls; a NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let c = CString::new(src).unwrap();
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        s
    }
}

/// A refused compile prints one `yakogl-refusal: compile` line, its
/// fields before the info log, a newline in the log as `\n`; the same
/// text compiled again (the remembered failure) prints the same line. A
/// compile error keeps its `glCompileShader(N):` line.
#[test]
fn a_refused_compile_prints_the_refusal_line_and_an_error_its_own() {
    let gl = fresh();
    with_refusing_backend(|| {
        let _ = gl.logs();
        const SRC: &str = "void main() { REFUSE; }";
        let s = fake_shader(GL_FRAGMENT_SHADER, SRC);
        assert_eq!(shader_iv(s, GL_COMPILE_STATUS), 0);
        let want = std::format!(
            "yakogl-refusal: compile errno=-{} shader={s} stage=fragment bytes={}: {}",
            util::ENOTSUP,
            SRC.len(),
            FAKE_COMPILE_REFUSAL.replace('\n', "\\n")
        );
        assert_eq!(gl.logs(), std::vec![refusal::FORM_LINE.to_string(), want.clone()], "the form line first");
        // SAFETY: plain GL call.
        unsafe { glCompileShader(s) };
        assert_eq!(gl.logs(), std::vec![want], "the remembered failure is told the same way");
        let e = fake_shader(GL_VERTEX_SHADER, "WRONG");
        assert_eq!(
            gl.logs(),
            std::vec![std::format!("glCompileShader({e}): {FAKE_COMPILE_ERROR} [vertex stage, 5 bytes]")]
        );
    });
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// The link refusal of #25312, whose text has no word "refused": one
/// `yakogl-refusal: link` line with the back end's errno; a link error
/// of the back end (-EINVAL) keeps its `glLinkProgram(N):` line.
#[test]
fn a_refused_link_prints_the_refusal_line_and_a_link_error_its_own() {
    let gl = fresh();
    with_refusing_backend(|| {
        let v = fake_shader(GL_VERTEX_SHADER, "void main() {}");
        let f = fake_shader(GL_FRAGMENT_SHADER, "void main() {}");
        // SAFETY: plain GL calls.
        let p = unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            p
        };
        for (rc, want) in [
            (
                -util::ENOTSUP,
                std::vec![
                    refusal::FORM_LINE.to_string(),
                    std::format!("yakogl-refusal: link errno=-{} program={p}: {FAKE_LINK_REFUSAL}", util::ENOTSUP),
                ],
            ),
            (-util::EINVAL, std::vec![std::format!("glLinkProgram({p}): {FAKE_LINK_ERROR}")]),
        ] {
            FAKE_LINK_RC.store(rc, Ordering::Relaxed);
            let _ = gl.logs();
            // SAFETY: plain GL call.
            unsafe { glLinkProgram(p) };
            assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
            assert_eq!(gl.logs(), want);
        }
        FAKE_LINK_RC.store(0, Ordering::Relaxed);
        let _ = gl.logs();
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
        assert_eq!(gl.logs(), Vec::<String>::new(), "a link that works prints nothing");
    });
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// A link that fails says why on the console, once: the line is the
/// program's info log, as glCompileShader's is the shader's. A link
/// that works prints nothing, and a call that is a GL error only the
/// error's own line.
#[test]
fn a_failed_link_prints_its_info_log_on_the_console() {
    let gl = fresh();
    /* nothing attached */
    // SAFETY: plain GL call.
    let empty = unsafe { glCreateProgram() };
    /* the vertex shader does not write the fragment shader's varying */
    let (unpaired, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
    let (good, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    let _ = gl.logs();
    for (i, p) in [empty, unpaired].into_iter().enumerate() {
        // SAFETY: plain GL call.
        unsafe { glLinkProgram(p) };
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        let mut lines = gl.logs();
        /* the run's first link line comes after the refusal form line */
        if i == 0 {
            assert_eq!(lines.first().map(String::as_str), Some(refusal::FORM_LINE), "{lines:?}");
            lines.remove(0);
        }
        let [line] = lines.as_slice() else {
            panic!("one line for program {p}: {lines:?}");
        };
        let said = line.strip_prefix(&format!("glLinkProgram({p}): ")).unwrap_or_else(|| panic!("{line}"));
        let log = info_log(p);
        /* a line holds OSAL_LOG_LINE_MAX - 1 bytes: a longer log is cut there */
        assert!(!said.is_empty() && log.starts_with(said), "{line} / {log}");
        assert!(said == log || line.len() == crate::osal::OSAL_LOG_LINE_MAX - 1, "{line} / {log}");
    }
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(good) };
    assert_eq!(get_iv(good, GL_LINK_STATUS), 1);
    assert_eq!(gl.logs(), Vec::<String>::new());
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(good + 100) };
    assert_eq!(gl.error(), GL_INVALID_VALUE);
    assert_eq!(gl.logs(), ["GL error 0x501 in glLinkProgram"]);
}

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn link_patches_the_fs_inputs_to_the_vs_outputs_by_name() {
    let gl = fresh();
    let p = gl.program("xlink.vert", "xlink.frag");
    let c = gl.ctx();
    let pr = &c.objs_ref().programs[obj_index(p)];
    for fin in &pr.rfs.varyings[..pr.rfs.num_varyings as usize] {
        let out = pr.rvs.varyings[..pr.rvs.num_varyings as usize]
            .iter()
            .find(|o| util::name_bytes(&o.name) == util::name_bytes(&fin.name))
            .unwrap();
        assert_eq!(fin.vtxout_off, out.vtxout_off);
    }
}

#[test]
fn link_snapshots_the_shaders_so_later_source_changes_do_not_matter() {
    let gl = fresh();
    let (p, _, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        let strings = [c"garbage".as_ptr()];
        glShaderSource(f, 1, strings.as_ptr(), core::ptr::null());
        glCompileShader(f);
    }
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!(loc(p, "u_color"), 0);
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "the relink sees the broken shader");
}

#[test]
fn link_of_an_unknown_program_is_an_error() {
    let gl = fresh();
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(7) };
    assert_ne!(gl.error(), GL_NO_ERROR);
}

#[test]
fn relink_resets_uniform_values_and_sampler_units() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "uv.vert", "texture2.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        glUseProgram(p);
        glUniform1i(loc(p, "u_tex1"), 5);
        assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit[1], 5);
        glLinkProgram(p);
    }
    assert_eq!(gl.ctx().objs().programs[obj_index(p)].fs_sampler_unit, [0; CAP_SAMPLERS]);

    let (q, _, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(q);
        glUseProgram(q);
        glUniform4f(loc(q, "u_color"), 1.0, 2.0, 3.0, 4.0);
        assert_eq!(fs_bits(&gl, q, 0, 4), fbits(&[1.0, 2.0, 3.0, 4.0]));
        glLinkProgram(q);
    }
    assert_eq!(fs_bits(&gl, q, 0, 4), [0; 4], "GL: a successful link initialises every uniform to 0");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn failed_relink_invalidates_the_locations() {
    let gl = fresh();
    let (p, _, f) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        glUseProgram(p);
        let l = loc(p, "u_color");
        assert_eq!(l, 0);
        glDetachShader(p, f);
        glLinkProgram(p);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
        assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
        assert_eq!(gl.error(), GL_NO_ERROR);

        assert_eq!(loc(p, "u_color"), -1);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "glGetUniformLocation on an unlinked program");
        glUniform4f(l, 1.0, 1.0, 1.0, 1.0);
        assert_eq!(gl.error(), GL_INVALID_OPERATION, "the old location is dead");
        let mut out = [0f32; 4];
        glGetUniformfv(p, l, out.as_mut_ptr());
        assert_eq!(gl.error(), GL_INVALID_OPERATION);
    }
}

#[test]
fn relink_with_other_shaders_renumbers_the_locations() {
    let gl = fresh();
    let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    // SAFETY: plain GL calls.
    unsafe {
        glLinkProgram(p);
        assert_eq!(loc(p, "u_color"), 0);
        glDetachShader(p, v);
        glAttachShader(p, gl.shader(GL_VERTEX_SHADER, "mvp.vert"));
        glLinkProgram(p);
    }
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!(loc(p, "u_mvp"), 0, "vertex-stage uniforms come first");
    assert_eq!(loc(p, "u_color"), 1);
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn uniform_after_handle_reuse_is_not_mistaken_for_a_sampler() {
    let gl = fresh();
    let textured = gl.program("uv.vert", "texture.frag"); /* u_tex: location 0, a sampler */
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(textured);
        let colored = gl.program("passthrough.vert", "uniform_color.frag");
        assert_eq!(colored, textured, "the handle is reused");
        glUseProgram(colored);
        glUniform4f(loc(colored, "u_color"), 0.25, 0.5, 0.75, 1.0);
        assert_eq!(gl.error(), GL_NO_ERROR);
        assert_eq!(fs_bits(&gl, colored, 0, 4), fbits(&[0.25, 0.5, 0.75, 1.0]));
    }
}

#[test]
fn build_locations_clears_the_sampler_flag_of_a_reused_slot() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rfs, std::vec![sampler("s", 0)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert!(tab.u[0].fs_sampler);
    set_table(&mut p.rfs, std::vec![uni("f", 0, 1, GL_FLOAT, 1)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert!(!tab.u[0].fs_sampler);
}
