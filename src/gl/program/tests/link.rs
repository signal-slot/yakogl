// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! link.

use super::*;

#[test]
#[cfg(feature = "gpu-powervr")] /* the PowerVR table's own values */
fn link_success_sets_status_and_an_empty_log() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "main.vert", "fill_color.frag");
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    /* GL: the link does not validate. GL_VALIDATE_STATUS is what the last
     * glValidateProgram decided, and there has not been one. */
    assert_eq!(get_iv(p, GL_VALIDATE_STATUS), 0);
    assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), 0);
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 2);
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
    assert_eq!(gl.error(), GL_NO_ERROR);
}

#[test]
fn link_without_both_compiled_stages_fails_with_a_log() {
    let gl = fresh();
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glLinkProgram(p);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "nothing attached");
        let log = info_log(p);
        assert!(log.contains("vertex and fragment shaders must be attached and compiled"), "{log}");
        assert_eq!(get_iv(p, GL_INFO_LOG_LENGTH), log.len() as GLint + 1);

        glAttachShader(p, gl.shader(GL_VERTEX_SHADER, "passthrough.vert"));
        glLinkProgram(p);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "no fragment shader");

        let f = glCreateShader(GL_FRAGMENT_SHADER);
        /* not GLSL: the offline table lacks it and the online compiler
         * refuses it, so no back end gives a linkable fragment stage */
        let strings = [c"void main() { not glsl }".as_ptr()];
        glShaderSource(f, 1, strings.as_ptr(), core::ptr::null());
        glCompileShader(f);
        glAttachShader(p, f);
        glLinkProgram(p);
        assert_eq!(get_iv(p, GL_LINK_STATUS), 0, "fragment shader failed to compile");
        assert!(get_iv(p, GL_INFO_LOG_LENGTH) > 0);
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "a link failure is not a GL error");
}

#[test]
fn link_fails_when_the_vs_does_not_write_an_fs_varying() {
    let gl = fresh();
    let (p, _, _) = attached(&gl, "passthrough.vert", "texture.frag");
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    /* the vertex shader does not declare v_uv at all; each back end says
     * so in its own words (the online one: src/shaderc/online/v3d_abi.rs,
     * backend.rs `a_varying_the_vertex_shader_never_declares_is_not_declared`) */
    let want = if cfg!(feature = "no-shader-table") {
        "fragment varying 'v_uv' is not declared in the vertex shader"
    } else {
        "'v_uv' is not written by the vertex shader"
    };
    let log = info_log(p);
    assert!(log.contains(want), "{log}");
    assert_eq!(get_iv(p, GL_ACTIVE_UNIFORMS), 0);
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 0);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
