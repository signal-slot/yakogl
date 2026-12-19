// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the program's vertex shader for its fragment shader (the Mali) A fragment shader that reads part of a varying makes the Mali's link keep only those components, so glLinkProgram builds the program's vertex shader for them (`compile_vs_linked` with no map, frag.rs `compact`). It lives as the attribute relink's does: the program holds it, a relink replaces it, a delete lets it go..

use super::*;

#[cfg(feature = "gpu-mali")]
#[test]
#[ignore = "https://github.com/signal-slot/yakogl/issues/7073: the partial-varying link keeps the whole varying (mask 0b111), not only the lanes the fragment shader reads"]
fn a_program_s_vertex_shader_is_built_for_a_fragment_shader_that_reads_part_of_a_varying() {
    use crate::shaderc::online::backend::holders;
    let gl = fresh();
    const VS: &str =
        "attribute vec2 pos; attribute vec3 col; varying vec3 vcol; void main(){ vcol = col; gl_Position = vec4(pos, 0.0, 1.0); }";
    const PART_FS: &str =
        "precision mediump float; varying vec3 vcol; void main(){ gl_FragColor = vec4(vcol.y, 0.5, 0.25, 1.0); }";
    const WHOLE_FS: &str = "precision mediump float; varying vec3 vcol; void main(){ gl_FragColor = vec4(vcol, 1.0); }";
    let (vs, part, whole) =
        (compiled(GL_VERTEX_SHADER, VS), compiled(GL_FRAGMENT_SHADER, PART_FS), compiled(GL_FRAGMENT_SHADER, WHOLE_FS));
    let own = gl.ctx().objs_ref().shaders[obj_index(vs)].compiled_shader;
    // SAFETY: plain GL calls on the test's context.
    let p = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, part);
        glLinkProgram(p);
        p
    };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    let built = gl.ctx().objs_ref().programs[obj_index(p)].rvs;
    assert_ne!(built.priv_, own.priv_, "the program's vertex shader is its own record");
    assert_eq!(holders(&built), Some(1), "held by the program alone");
    let slot = crate::shaderc::online::mali::MaliShader::of(&built).expect("a Mali record").varyings[1];
    assert_eq!((slot.varying, slot.offset, slot.mask), (Some(0), 0, 0b010), "vcol.y alone, at offset 0");
    /* a relink of the same pair takes the same record (the cache) */
    // SAFETY: as above.
    unsafe { glLinkProgram(p) };
    assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.priv_, built.priv_);
    assert_eq!(holders(&built), Some(1), "the relink let go of its old copy");
    /* a relink with a fragment shader that reads all of vcol: the
     * shader's own vertex code is the program's, the built one goes */
    // SAFETY: as above.
    unsafe {
        glDetachShader(p, part);
        glAttachShader(p, whole);
        glLinkProgram(p);
    }
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.priv_, own.priv_);
    assert_eq!(holders(&built), None, "the built vertex shader is freed");
    /* built again, then the program deleted: freed with it */
    // SAFETY: as above.
    unsafe {
        glDetachShader(p, whole);
        glAttachShader(p, part);
        glLinkProgram(p);
    }
    let again = gl.ctx().objs_ref().programs[obj_index(p)].rvs;
    assert_eq!(holders(&again), Some(1));
    // SAFETY: as above.
    unsafe { glDeleteProgram(p) };
    assert_eq!(holders(&again), None, "deleting the program frees its vertex shader");
    assert_eq!(gl.error(), GL_NO_ERROR);
}
