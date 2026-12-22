// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the link-time attribute layout (SHADERC_NOTES.md) A fake back end stands in for the compilers' halves: its vertex compile leaves the layout to the link when the source says so ("LAYOUT_AT_LINK", with the declared list dEQP's max_* shapes have), and its link-time compile records the map it is handed and answers one row per active location..

use super::*;

/// dEQP bind_aliasing.max_cond_float: 17 floats a_0..a_16, a_0 and a_16
/// bound to one location, the rest one each.
fn declared_17() -> &'static [ShcAttribBinding] {
    static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
    D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, GL_FLOAT, 1)).collect())
}

/// declared_17 from a compile that does not describe its attributes
/// (no gl_type, no active): the record's rows answer the queries.
fn declared_17_bare() -> &'static [ShcAttribBinding] {
    static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
    D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, 0, 0)).collect())
}

/// dEQP max_inactive's shape: 17 declared, a_5 never read.
fn declared_17_inactive() -> &'static [ShcAttribBinding] {
    static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
    D.get_or_init(|| (0..17).map(|i| decl(&std::format!("a_{i}"), 1, GL_FLOAT, (i != 5) as u8)).collect())
}

/// Aliased names of different types: v (vec4) and m (mat2) bound to one
/// location, u (vec3) declared but not read.
fn declared_typed() -> &'static [ShcAttribBinding] {
    static D: std::sync::OnceLock<Vec<ShcAttribBinding>> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        std::vec![decl("v", 1, GL_FLOAT_VEC4, 1), decl("u", 1, GL_FLOAT_VEC3, 0), decl("m", 2, GL_FLOAT_MAT2, 1)]
    })
}

/// The map the last link-time compile was handed, and how many ran.
static LAST_MAP: std::sync::Mutex<Option<(ShcAttribMap, u32)>> = std::sync::Mutex::new(None);

unsafe extern "C" fn fake_compile(
    stage: u32,
    glsl: *const c_char,
    out: *mut ShcShader,
    _log: *mut c_char,
    _log_sz: usize,
) -> i32 {
    // SAFETY: the caller passes a NUL-terminated source and a writable out.
    let src = unsafe { util::cstr_bytes(glsl) };
    let mut sh = ShcShader::ZERO;
    if stage == shaderc::SHC_STAGE_VERTEX && src.windows(14).any(|w| w == b"LAYOUT_AT_LINK") {
        let has = |k: &[u8]| src.windows(k.len()).any(|w| w == k);
        let d = if has(b"BARE") {
            declared_17_bare()
        } else if has(b"INACTIVE") {
            declared_17_inactive()
        } else if has(b"TYPED") {
            declared_typed()
        } else {
            declared_17()
        };
        sh.layout_at_link = 1;
        sh.declared = d.as_ptr();
        sh.num_declared = d.len() as u8;
    } else if stage == shaderc::SHC_STAGE_VERTEX {
        /* two ordinary attributes */
        for (i, n) in ["p", "q"].iter().enumerate() {
            sh.attribs[i] = ShcAttrib {
                location: i as u8,
                components: 4,
                name: util::cname::<32>(n),
                gl_type: GL_FLOAT_VEC4 as u16,
                ..ShcAttrib::ZERO
            };
        }
        sh.num_attribs = 2;
    }
    // SAFETY: as above.
    unsafe { *out = sh };
    0
}

unsafe extern "C" fn fake_relink(
    glsl: *const c_char,
    map: *const ShcAttribMap,
    _fs: *const ShcShader,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    /* the call for the fragment shader on every link: nothing to build */
    if map.is_null() {
        return 1;
    }
    // SAFETY: the caller passes a valid map, source, out and log.
    let (map, src) = unsafe { (*map, util::cstr_bytes(glsl)) };
    let mut last = LAST_MAP.lock().unwrap();
    let runs = last.map_or(0, |l| l.1) + 1;
    *last = Some((map, runs));
    if src.windows(13).any(|w| w == b"FAIL_AT_LINK_") {
        use core::fmt::Write as _;
        // SAFETY: as above.
        let mut w = unsafe { util::CStrWriter::new(log, log_sz) };
        let _ = write!(w, "VtxIn needed 65");
        return -util::EINVAL;
    }
    /* one row per active location, the first name there */
    let mut sh = ShcShader::ZERO;
    let mut n = 0;
    for d in map.b[..map.count as usize].iter().filter(|d| d.location != SHC_ATTRIB_NO_LOCATION) {
        if !sh.attribs[..n].iter().any(|a| a.location == d.location) && n < 16 {
            sh.attribs[n] = ShcAttrib { location: d.location, components: 1, name: d.name, ..ShcAttrib::ZERO };
            n += 1;
        }
    }
    sh.num_attribs = n as u8;
    // SAFETY: as above.
    unsafe { *out = sh };
    0
}

static FAKE_LAYOUT: shaderc::ShcBackend = shaderc::ShcBackend {
    compile: Some(fake_compile),
    link: None,
    blend_variant: None,
    compile_vs_linked: Some(fake_relink),
    lod_sensitivity: None,
    sampler_variant: None,
    vertex_variant: None,
};

/// Compile and link `vs` with the fake back end after `binds`; the
/// program, its VS object, and the map the link-time compile got.
fn link_with_layout(vs: &str, binds: &[(&str, GLuint)]) -> (GLuint, GLuint, Option<(ShcAttribMap, u32)>) {
    *LAST_MAP.lock().unwrap() = None;
    // SAFETY: TestGl serialises the tests; the back end is restored right after.
    unsafe {
        let saved = shaderc::g_shaderc;
        shaderc::g_shaderc = &FAKE_LAYOUT;
        let sh = |ty: GLenum, t: &str| {
            let s = glCreateShader(ty);
            let c = CString::new(t).unwrap();
            let p: [*const c_char; 1] = [c.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            s
        };
        let p = glCreateProgram();
        let v = sh(GL_VERTEX_SHADER, vs);
        glAttachShader(p, v);
        glAttachShader(p, sh(GL_FRAGMENT_SHADER, "void main() {}"));
        for (n, i) in binds {
            let c = CString::new(*n).unwrap();
            glBindAttribLocation(p, *i, c.as_ptr());
        }
        glLinkProgram(p);
        shaderc::g_shaderc = saved;
        (p, v, *LAST_MAP.lock().unwrap())
    }
}

/// max_cond_float: 17 declared floats, a_0 and a_16 on location 0, the
/// rest bound one each. The compile reports COMPILE_STATUS true (dEQP
/// reads vertexCompileOk: today's failure), the link hands the back end
/// the map with the aliased pair on one location, and the program links
/// with 16 active locations; the aliased name the record gave no row
/// still answers glGetAttribLocation.
#[test]
fn a_vertex_shader_with_more_attributes_than_locations_links_with_the_bindings() {
    let gl = fresh();
    let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    binds.push(("a_16".into(), 0));
    let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, v, map) = link_with_layout("LAYOUT_AT_LINK", &b);
    assert_eq!(shader_iv(v, GL_COMPILE_STATUS), 1, "compiled for its reflection, laid out at link");
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    let (map, runs) = map.expect("the link-time compile ran");
    assert_eq!((map.count, runs), (17, 1));
    let loc_of = |n: &str| map.b[..17].iter().find(|d| util::name_bytes(&d.name) == n.as_bytes()).unwrap().location;
    assert_eq!((loc_of("a_0"), loc_of("a_16"), loc_of("a_15")), (0, 0, 15), "the aliased pair on one location");
    let name = CString::new("a_16").unwrap();
    // SAFETY: a NUL-terminated name.
    assert_eq!(unsafe { glGetAttribLocation(p, name.as_ptr()) }, 0);
    assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.num_attribs, 16, "one row per active location");
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// Unbound attributes take the lowest free locations around the bound
/// ones; a failing link-time compile is a LINK error carrying the
/// compiler's own log; a program with no alias and nothing deferred
/// never reaches the link-time compile.
#[test]
fn the_link_time_layout_packs_unbound_attributes_and_reports_a_failed_recompile() {
    let _gl = fresh();
    /* a_3 and a_16 share 0, a_9 has 1: the other 14 fill 2..15 in order */
    let (_, _, map) = link_with_layout("LAYOUT_AT_LINK", &[("a_3", 0), ("a_16", 0), ("a_9", 1)]);
    let (map, _) = map.unwrap();
    let loc_of = |n: &str| map.b[..17].iter().find(|d| util::name_bytes(&d.name) == n.as_bytes()).unwrap().location;
    assert_eq!((loc_of("a_3"), loc_of("a_9"), loc_of("a_0"), loc_of("a_1")), (0, 1, 2, 3));
    /* 17 unaliased attributes cannot all have a location */
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK", &[]);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    assert_eq!(
        info_log(p),
        "link error: the vertex shader's attributes do not fit MAX_VERTEX_ATTRIBS = 16 \
         (OpenGL ES 2.0.25 section 2.10.4): no 1 free location(s) left for 'a_16'"
    );
    let mut b: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    b.push(("a_16".into(), 3));
    let b: Vec<(&str, GLuint)> = b.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, v, _) = link_with_layout("LAYOUT_AT_LINK FAIL_AT_LINK_", &b);
    assert_eq!(shader_iv(v, GL_COMPILE_STATUS), 1);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    assert!(info_log(p).contains("VtxIn needed 65"), "the compiler's log: {}", info_log(p));
    let (p, _, map) = link_with_layout("plain", &[]);
    assert_eq!((get_iv(p, GL_LINK_STATUS), map.is_none()), (1, true), "no alias, nothing deferred");
    let (p, _, map) = link_with_layout("plain", &[("p", 2), ("q", 2)]);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    assert_eq!(map.map(|m| m.1), Some(1), "two bound to one location: the layout is compiled in");
}

fn active_attrib(p: GLuint, i: GLuint) -> (String, GLenum, GLint, GLenum) {
    let (mut len, mut size, mut ty) = (0, 0, 0);
    let mut buf = [0 as c_char; 64];
    // SAFETY: out-params sized as glGetActiveAttrib writes them.
    unsafe { glGetActiveAttrib(p, i, buf.len() as GLsizei, &mut len, &mut size, &mut ty, buf.as_mut_ptr()) };
    let name = String::from_utf8_lossy(util::name_bytes(&buf)).into_owned();
    (name, ty, size, unsafe { crate::gl::state::glGetError() })
}

/// max_cond_float: 17 active names over 16 locations. Every one is an
/// active attribute (dEQP: "Active attribute a_16 wasn't returned by
/// glGetActiveAttrib()"), at the location the link decided, though the
/// record has one row per location.
#[test]
fn a_relinked_program_lists_every_active_name_though_two_share_a_location() {
    let gl = fresh();
    let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    binds.push(("a_16".into(), 0));
    let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK", &b);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(gl.ctx().objs_ref().programs[obj_index(p)].rvs.num_attribs, 16, "one row per active location");
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 17);
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTE_MAX_LENGTH), 5, "\"a_16\" and its NUL");
    let names: Vec<String> = (0..17).map(|i| active_attrib(p, i).0).collect();
    for i in 0..17 {
        assert!(names.contains(&std::format!("a_{i}")), "a_{i} is listed: {names:?}");
    }
    assert_eq!(active_attrib(p, 16), ("a_16".into(), GL_FLOAT, 1, GL_NO_ERROR));
    assert_eq!(active_attrib(p, 17).3, GL_INVALID_VALUE);
    assert_eq!((attrib_loc(p, "a_16"), attrib_loc(p, "a_0"), attrib_loc(p, "a_15")), (0, 0, 15));
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// A declared attribute the shader never reads is not active: not
/// listed, no location, and it takes no location from the others.
#[test]
fn a_relinked_program_leaves_a_declared_but_unread_attribute_out() {
    let _gl = fresh();
    let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    binds.push(("a_16".into(), 5));
    let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK INACTIVE", &b);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 16);
    assert!((0..16).all(|i| active_attrib(p, i).0 != "a_5"));
    assert_eq!((attrib_loc(p, "a_5"), attrib_loc(p, "a_16")), (-1, 5));
    /* unbound: the 16 read ones fit the 16 locations (max_inactive_*) */
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK INACTIVE", &[]);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!((attrib_loc(p, "a_4"), attrib_loc(p, "a_6"), attrib_loc(p, "a_16")), (4, 5, 15));
}

/// Two names of different types on one location: each is reported with
/// its own declared type, the matrix as one attribute of size 1.
#[test]
fn aliased_names_keep_their_declared_types() {
    let _gl = fresh();
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK TYPED", &[("v", 3), ("m", 3)]);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
    assert_eq!(active_attrib(p, 0), ("v".into(), GL_FLOAT_VEC4, 1, GL_NO_ERROR));
    assert_eq!(active_attrib(p, 1), ("m".into(), GL_FLOAT_MAT2, 1, GL_NO_ERROR));
    assert_eq!((attrib_loc(p, "v"), attrib_loc(p, "m"), attrib_loc(p, "u")), (3, 3, -1));
}

/// A compile that does not describe its declared attributes (a back end
/// from before gl_type/active): the queries answer from the rows, as
/// before, and a relink without them does not lose an attribute.
#[test]
fn an_undescribed_declared_list_answers_from_the_rows() {
    let _gl = fresh();
    let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    binds.push(("a_16".into(), 0));
    let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK BARE", &b);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 16, "the rows");
    assert_eq!(attrib_loc(p, "a_16"), 0, "the bindings, as before");
}

/// A relink with plain rows (bindings that alias, nothing deferred):
/// the map built from the rows says what they said.
#[test]
fn a_map_built_from_rows_carries_their_types() {
    let _gl = fresh();
    let (p, _, map) = link_with_layout("plain", &[("p", 2), ("q", 2)]);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1);
    let (map, _) = map.unwrap();
    assert!(map.b[..2].iter().all(|d| d.active == 1 && d.gl_type == GL_FLOAT_VEC4 as u16));
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 2);
    assert_eq!((attrib_loc(p, "p"), attrib_loc(p, "q")), (2, 2));
}

#[test]
fn every_es2_uniform_type_is_enumerated_and_reported_as_itself() {
    /* `dEQP-GLES2.functional.state_query.shader.program_active_uniform_types`,
     * the one survivor of the 8b5428a sweep ("got invalid value"). It
     * builds a program carrying one uniform of each ES 2.0 type and
     * compares what glGetActiveUniform reports, type for type. The two
     * opaque types are the suspects -- a sampler has no block offset, so
     * it reaches the enumeration by a different route than a float does --
     * which is what this pins. */
    let gl = fresh();
    let types: [(&str, u32, u16); 17] = [
        ("u_float", GL_FLOAT, 1),
        ("u_vec2", GL_FLOAT_VEC2, 2),
        ("u_vec3", GL_FLOAT_VEC3, 3),
        ("u_vec4", GL_FLOAT_VEC4, 4),
        ("u_int", GL_INT, 1),
        ("u_ivec2", GL_INT_VEC2, 2),
        ("u_ivec3", GL_INT_VEC3, 3),
        ("u_ivec4", GL_INT_VEC4, 4),
        ("u_bool", GL_BOOL, 1),
        ("u_bvec2", GL_BOOL_VEC2, 2),
        ("u_bvec3", GL_BOOL_VEC3, 3),
        ("u_bvec4", GL_BOOL_VEC4, 4),
        ("u_mat2", GL_FLOAT_MAT2, 4),
        ("u_mat3", GL_FLOAT_MAT3, 12),
        ("u_mat4", GL_FLOAT_MAT4, 16),
        ("u_sampler2D", GL_SAMPLER_2D, 1),
        ("u_samplerCube", GL_SAMPLER_CUBE, 1),
    ];
    let mut vs = std::vec::Vec::new();
    let mut off = 0u16;
    for (name, t, dwords) in types {
        if t == GL_SAMPLER_2D || t == GL_SAMPLER_CUBE {
            let mut u = uni(name, SHC_UNIFORM_NO_BLOCK, 1, t, 1);
            u.binding = if t == GL_SAMPLER_2D { 0 } else { 1 };
            vs.push(u);
        } else {
            vs.push(uni(name, off, dwords, t, 1));
            off += dwords.max(4); /* vec4-strided, so nothing overlaps */
        }
    }
    let prog = fake_program(&gl, vs, std::vec![]);

    let mut count = 0 as GLint;
    // SAFETY: plain GL calls; one GLint out.
    unsafe { glGetProgramiv(prog, GL_ACTIVE_UNIFORMS, &mut count) };
    assert_eq!(count, types.len() as GLint, "every type is one active uniform");

    /* Collect what is reported, then compare as a set: the enumeration
     * order is ours to choose, the names and types are not. */
    let mut seen = std::vec::Vec::new();
    for i in 0..count {
        let (mut size, mut kind) = (0 as GLint, 0 as GLenum);
        let mut name = [0 as c_char; 64];
        // SAFETY: one GLint, one GLenum and 64 bytes of name.
        unsafe {
            glGetActiveUniform(
                prog,
                i as GLuint,
                name.len() as GLsizei,
                core::ptr::null_mut(),
                &mut size,
                &mut kind,
                name.as_mut_ptr(),
            )
        };
        assert_eq!(gl.error(), GL_NO_ERROR, "index {i} of {count}");
        assert_eq!(size, 1, "none of these is an array");
        // SAFETY: the writer NUL-terminated it.
        let n = unsafe { util::cstr_bytes(name.as_ptr()) };
        seen.push((String::from_utf8(n.to_vec()).unwrap(), kind));
    }
    for (name, t, _) in types {
        let got = seen.iter().find(|(n, _)| n == name);
        let Some((_, kind)) = got else {
            panic!("{name} is missing from the enumeration: {seen:?}");
        };
        assert_eq!(*kind, t, "{name} is reported as 0x{kind:x}, not 0x{t:x}");
    }
}

/// A share group that goes while a relinked program lives gives back the
/// program's blocks (the active attribute list, a long bind name), and the
/// next group at its index starts clean: a new program in the same slot
/// has no active attribute and no location for the old names. Until issue
/// #31259 the group's teardown left the program's side state in place: the
/// blocks stayed on the heap (1,803 bytes here), which is what this test
/// fails on without the fix. The list and the `relinked` flag stayed in
/// the slot too; the queries below did not read them for an unlinked
/// program, and they pin that it stays so.
#[test]
fn a_group_that_goes_with_a_relinked_program_leaves_nothing_for_the_next_group() {
    use crate::backend::GLES_SURF_RGBA8888;
    use crate::gl::context::{
        gl_context_create_for_surface, gl_context_destroy, gl_context_set_current, GROUP_NONE, MAX_SHARE_GROUPS,
    };
    use crate::osal::{self, OsalGpuMem, OSAL_MEM_DATA};
    if MAX_SHARE_GROUPS < 2 {
        return; /* no second group in this build */
    }
    let gl = fresh();
    let restore = gl.ctx() as *const GlContext as *mut GlContext;
    let mut surface = OsalGpuMem::ZERO;
    assert_eq!(osal::gpu_alloc(crate::gl::context::heap_data(), 4 * 4 * 4, OSAL_MEM_DATA, &mut surface), 0);
    /* a context with a group of its own, current */
    let mut own = || {
        // SAFETY: a live surface; tests are serialised by the TestGl guard.
        let c = unsafe { gl_context_create_for_surface(&mut surface, 4, 4, GLES_SURF_RGBA8888, 0, GROUP_NONE) };
        assert!(!c.is_null());
        // SAFETY: just made.
        (c, unsafe { (*c).group })
    };
    let start = util::heap_thread_net();
    let (a, group) = own();
    let long = "a_16_with_a_name_longer_than_the_32_bytes_the_bind_record_holds";
    let mut binds: Vec<(String, GLuint)> = (0..16).map(|i| (std::format!("a_{i}"), i)).collect();
    binds.push(("a_16".into(), 0));
    binds.push((long.into(), 3));
    let b: Vec<(&str, GLuint)> = binds.iter().map(|(n, i)| (n.as_str(), *i)).collect();
    let (p, _, _) = link_with_layout("LAYOUT_AT_LINK", &b);
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
    assert_eq!(get_iv(p, GL_ACTIVE_ATTRIBUTES), 17, "the relinked program's own list");
    assert!(util::heap_thread_net().wrapping_sub(start) > 0, "the program holds heap blocks");
    // SAFETY: the context made above; the program is still alive in its group.
    unsafe { gl_context_destroy(a) };
    assert_eq!(util::heap_thread_net().wrapping_sub(start), 0, "the group gave back its programs' blocks");

    let (c, again) = own();
    assert_eq!(again, group, "the next group takes the index");
    // SAFETY: plain GL calls on the current context.
    unsafe {
        let q = glCreateProgram();
        assert_eq!(q, p, "the same slot");
        assert_eq!(get_iv(q, GL_ACTIVE_ATTRIBUTES), 0);
        let name = CString::new("a_16").unwrap();
        assert_eq!(glGetAttribLocation(q, name.as_ptr()), -1);
        gl_context_destroy(c);
        gl_context_set_current(restore);
    }
    osal::gpu_free(&mut surface);
    assert_eq!(gl.error(), GL_NO_ERROR);
}
