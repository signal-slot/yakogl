// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the sampler counts (ES 2.0.25 2.10.4, 2.10.5; check_sampler_counts).

use super::*;

fn sampler_count_message(who: &str, used: usize, max: usize, cap: &str) -> String {
    std::format!("link error: {who} {used} active samplers; this implementation exposes {max} ({cap})")
}

/// Run the check on two hand-built stages; the log text on a refusal.
fn sampler_check(vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
    sampler_check_against(&SAMPLER_LIMITS, vs, fs)
}

/// The same, against other limits.
fn sampler_check_against(limits: &SamplerLimits, vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
    let (mut p, _, mut log) = blank();
    set_table(&mut p.rvs, vs);
    set_table(&mut p.rfs, fs);
    check_sampler_counts_against(&p.rvs, &p.rfs, limits, &mut log)
        .map_err(|()| String::from_utf8(log_text(&log).to_vec()).unwrap())
}

/// The limits with the combined one at 16, its value before it became
/// 32: the only way to reach the combined rule (see
/// [`check_sampler_counts`]).
const COMBINED_16: SamplerLimits = SamplerLimits { combined: 16, ..SAMPLER_LIMITS };

#[test]
fn sampler_counts_accept_each_stage_at_its_limit() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    assert_eq!(sampler_check(std::vec![samplers("v", 0, VS as u8)], std::vec![]), Ok(()));
    assert_eq!(sampler_check(std::vec![], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]), Ok(()));
    /* one sampler per row counts as one, like an array of one */
    let singles: Vec<ShcUniform> = (0..VS as u8).map(|i| sampler(&std::format!("v{i}"), i)).collect();
    assert_eq!(sampler_check(singles, std::vec![]), Ok(()));
}

/// Both stages at their own limits at once: 32 units on the V3D and the
/// PowerVR and the GC7000, all within the combined limit (it was 16,
/// and dEQP-GLES2 uniform_api's "18/20/28 combined units" cases were
/// refused).
#[test]
fn sampler_counts_accept_both_stages_at_their_limits() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    const { assert!(VS + CAP_TEXTURE_UNITS <= CAP_COMBINED_TEXTURE_UNITS) };
    assert_eq!(
        sampler_check(std::vec![samplers("v", 0, VS as u8)], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]),
        Ok(())
    );
}

#[test]
fn sampler_counts_refuse_a_vertex_shader_over_max_vertex_texture_image_units() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    assert_eq!(
        sampler_check(std::vec![samplers("v", 0, VS as u8 + 1)], std::vec![]),
        Err(sampler_count_message("the vertex shader uses", VS + 1, VS, "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS"))
    );
}

/// The GC7000 with sixteen vertex units: the link takes 9..16 vertex
/// samplers, alone and beside sixteen fragment ones, and refuses the
/// 17th with the limit it reports.
#[test]
#[cfg(feature = "gpu-vivante")]
fn sampler_counts_take_sixteen_gc7000_vertex_samplers() {
    const V: &str = "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS";
    let results: Vec<_> = (9..=17u8).map(|n| sampler_check(std::vec![samplers("v", 0, n)], std::vec![])).collect();
    let both = sampler_check(std::vec![samplers("v", 0, 16)], std::vec![samplers("f", 0, CAP_TEXTURE_UNITS as u8)]);
    for (n, r) in (9..=16).zip(&results) {
        assert_eq!(*r, Ok(()), "{n} vertex samplers");
    }
    assert_eq!(results[8], Err(sampler_count_message("the vertex shader uses", 17, 16, V)));
    assert_eq!(both, Ok(()), "16 + 16 is within the combined 32");
}

#[test]
fn sampler_counts_refuse_a_fragment_shader_over_max_texture_image_units() {
    let n = CAP_TEXTURE_UNITS + 1;
    /* two rows: the online compiler refuses more than 16 bindings in one stage, a table need not */
    let fs = std::vec![samplers("a", 0, 8), samplers("b", 8, (n - 8) as u8)];
    assert_eq!(
        sampler_check(std::vec![], fs),
        Err(sampler_count_message("the fragment shader uses", n, CAP_TEXTURE_UNITS, "GL_MAX_TEXTURE_IMAGE_UNITS"))
    );
}

#[test]
fn sampler_counts_refuse_two_stages_over_max_combined_texture_image_units() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    const C: usize = COMBINED_16.combined;
    /* each stage within its own limit, the sum one over the combined one */
    let v = VS.min(C);
    let f = C + 1 - v;
    assert!(f <= CAP_TEXTURE_UNITS);
    /* at the limit; a row of zero elements would still count one (V3D: v = 16, f - 1 = 0) */
    let at_limit = if f > 1 { std::vec![samplers("f", 0, (f - 1) as u8)] } else { std::vec![] };
    assert_eq!(sampler_check_against(&COMBINED_16, std::vec![samplers("v", 0, v as u8)], at_limit), Ok(()));
    assert_eq!(
        sampler_check_against(&COMBINED_16, std::vec![samplers("v", 0, v as u8)], std::vec![samplers("f", 0, f as u8)]),
        Err(sampler_count_message(
            "the vertex and fragment shaders use",
            C + 1,
            C,
            "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS"
        ))
    );
}

/// ES 2.0.25 2.10.5: a unit both stages access counts as two against the
/// combined limit, so a sampler both stages declare and use counts once
/// per stage.
#[test]
fn sampler_counts_count_a_sampler_both_stages_use_once_per_stage() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    const C: usize = COMBINED_16.combined;
    let a = VS.min(C);
    let b = (C + 1).saturating_sub(2 * a);
    let mut fs = std::vec![samplers("s", 0, a as u8)];
    if b > 0 {
        fs.push(samplers("t", a as u8, b as u8));
    }
    assert!(a + b <= C, "counted once, the program would fit: {a} + {b}");
    assert_eq!(
        sampler_check_against(&COMBINED_16, std::vec![samplers("s", 0, a as u8)], fs),
        Err(sampler_count_message(
            "the vertex and fragment shaders use",
            2 * a + b,
            C,
            "GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS"
        ))
    );
}

/// Through glLinkProgram: the status stays false, the message is the
/// program's info log, and no GL error is recorded (a failed link is no
/// GL error).
/// End to end through glLinkProgram; the shaders come from the offline
/// table, which a `no-shader-table` build leaves out (the unit tests
/// above cover that build through the fake reflection tables).
#[cfg(not(feature = "no-shader-table"))]
#[test]
fn link_refuses_a_vertex_shader_over_max_vertex_texture_image_units() {
    use crate::backend::GLES_VS_TEX_UNITS as VS;
    let gl = fresh();
    let (p, v, _) = attached(&gl, "passthrough.vert", "uniform_color.frag");
    let c = gl.ctx();
    set_table(&mut c.shader(v).unwrap().compiled_shader, std::vec![samplers("v", 0, VS as u8 + 1)]);
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 0);
    assert_eq!(
        info_log(p),
        sampler_count_message("the vertex shader uses", VS + 1, VS, "GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS")
    );
    assert_eq!(gl.error(), GL_NO_ERROR);

    set_table(&mut c.shader(v).unwrap().compiled_shader, std::vec![samplers("v", 0, VS as u8)]);
    // SAFETY: plain GL call.
    unsafe { glLinkProgram(p) };
    assert_eq!(get_iv(p, GL_LINK_STATUS), 1, "{}", info_log(p));
}

/// A mat<N> attribute as the shader front end reflects it: N rows, one
/// per column, every one carrying the matrix's own name and gl_type.
fn matrix_attrib(p: &mut GlProgram, first: u8, columns: u8, name: &[u8], gl_type: u16) {
    for c in 0..columns {
        let i = (p.rvs.num_attribs + c) as usize;
        p.rvs.attribs[i].location = first + c;
        p.rvs.attribs[i].components = 4;
        p.rvs.attribs[i].gl_type = gl_type;
        util::set_name(&mut p.rvs.attribs[i].name, name);
    }
    p.rvs.num_attribs += columns;
}

#[test]
fn a_matrix_attributes_columns_are_one_attribute() {
    /* GL ES 2.0 2.10.4: a mat4 attribute is ONE active attribute at the
     * first of the four locations it occupies. The reflection has four
     * rows because the front end splits the matrix so pco_shc never sees
     * a matrix input. */
    let (mut p, _, mut log) = blank();
    p.rvs.attribs[0].location = 0;
    util::set_name(&mut p.rvs.attribs[0].name, b"pos");
    p.rvs.num_attribs = 1;
    matrix_attrib(&mut p, 1, 4, b"xf", GL_FLOAT_MAT4 as u16);
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
    let whole: std::vec::Vec<usize> = (0..p.rvs.num_attribs as usize).filter(|&i| attrib_is_whole(&p, i)).collect();
    assert_eq!(whole, std::vec![0, 1], "pos and the matrix's first column, not its other three");
    assert_eq!(attrib_base_location(&p, 1), 1);
    assert_eq!((0..4).map(|c| attrib_column(&p, 1 + c)).collect::<std::vec::Vec<u8>>(), std::vec![0, 1, 2, 3]);
}

#[test]
fn binding_a_matrix_attribute_moves_all_of_its_columns() {
    /* glBindAttribLocation("xf", 5) puts the mat4's columns at 5..8. The
     * columns share a name, so giving each of them the bound index would
     * make them collide with one another and fail the link. */
    let (mut p, _, mut log) = blank();
    p.rvs.attribs[0].location = 0;
    util::set_name(&mut p.rvs.attribs[0].name, b"pos");
    p.rvs.num_attribs = 1;
    matrix_attrib(&mut p, 1, 4, b"xf", GL_FLOAT_MAT4 as u16);
    util::set_name(&mut p.attrib_binds[0].name, b"xf");
    p.attrib_binds[0].index = 5;
    p.num_attrib_binds = 1;
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0, "{:?}", log_text(&log));
    assert_eq!(&p.attrib_app_index[1..5], &[5, 6, 7, 8]);
    assert_eq!(p.attrib_app_index[0], 0, "the other attribute is where it was");
}

#[test]
fn binding_a_matrix_attribute_past_the_inputs_fails_the_link() {
    /* A mat4 bound to index 14 would need 14..17, and there are 16. */
    let (mut p, _, mut log) = blank();
    matrix_attrib(&mut p, 0, 4, b"xf", GL_FLOAT_MAT4 as u16);
    util::set_name(&mut p.attrib_binds[0].name, b"xf");
    p.attrib_binds[0].index = MAX_VERTEX_ATTRIBS as u8 - 2;
    p.num_attrib_binds = 1;
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), -1);
    let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
    assert!(text.contains("'xf'") && text.contains("beyond"), "{text}");
}

#[test]
fn two_long_names_that_truncate_alike_are_still_two_attributes() {
    /* shc_attrib.name is 32 bytes, so these two differ only past its end
     * and read back as the same name. Grouping the columns of a matrix by
     * name alone would make the second a column of the first: one active
     * attribute instead of two, and a binding of that name would move
     * both. Only a matrix has columns, so the gl_type settles it. */
    let (mut p, _, mut log) = blank();
    let name = b"an_attribute_name_of_full_length";
    assert_eq!(name.len(), 32, "the name has to fill the field for this to bite");
    p.rvs.num_attribs = 2;
    for (i, a) in p.rvs.attribs.iter_mut().enumerate().take(2) {
        a.location = i as u8;
        a.components = 4;
        a.gl_type = GL_FLOAT_VEC4 as u16;
        util::set_name(&mut a.name, name);
    }
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
    assert_eq!(&p.attrib_app_index[..2], &[0, 1]);
    assert!(attrib_is_whole(&p, 0) && attrib_is_whole(&p, 1), "neither is a column of the other");
}

#[test]
fn build_attrib_indices_defaults_to_the_glsl_location() {
    let (mut p, _, mut log) = blank();
    p.rvs.num_attribs = 2;
    p.rvs.attribs[0].location = 0;
    p.rvs.attribs[1].location = 3;
    util::set_name(&mut p.rvs.attribs[0].name, b"a");
    util::set_name(&mut p.rvs.attribs[1].name, b"b");
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
    let identity: [u8; 16] = core::array::from_fn(|i| i as u8);
    assert_eq!(p.attrib_app_index, identity);
}

#[test]
fn build_attrib_indices_applies_binds_and_allows_aliasing() {
    let (mut p, _, mut log) = blank();
    p.rvs.num_attribs = 2;
    p.rvs.attribs[0].location = 0;
    p.rvs.attribs[1].location = 1;
    util::set_name(&mut p.rvs.attribs[0].name, b"a");
    util::set_name(&mut p.rvs.attribs[1].name, b"b");
    util::set_name(&mut p.attrib_binds[0].name, b"b");
    p.attrib_binds[0].index = 7;
    util::set_name(&mut p.attrib_binds[1].name, b"unused");
    p.attrib_binds[1].index = 0;
    p.num_attrib_binds = 2;
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
    assert_eq!(&p.attrib_app_index[..2], &[0, 7]);

    /* `b` onto 0, where `a` already is: aliasing, which the GL allows
     * (ES 2.0 2.10.4) and which this used to refuse. Both inputs then
     * read vertex attribute 0, and the draw path stages each separately.
     * dEQP's `bind_aliasing.cond_*` is this case. */
    p.attrib_binds[0].index = 0;
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0, "aliasing links");
    assert_eq!(&p.attrib_app_index[..2], &[0, 0], "both inputs read attribute 0");
    assert_eq!(log_text(&log), b"", "and a link that succeeds writes no error");
}

#[test]
fn build_attrib_indices_accepts_location_15() {
    let (mut p, _, mut log) = blank();
    p.rvs.num_attribs = 2;
    p.rvs.attribs[0].location = 15;
    p.rvs.attribs[1].location = 0;
    util::set_name(&mut p.rvs.attribs[0].name, b"a");
    util::set_name(&mut p.rvs.attribs[1].name, b"b");
    util::set_name(&mut p.attrib_binds[0].name, b"a");
    p.attrib_binds[0].index = 3;
    p.num_attrib_binds = 1;
    assert_eq!(build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log), 0);
    assert_eq!((p.attrib_app_index[15], p.attrib_app_index[0]), (3, 0));
}

#[test]
fn build_attrib_indices_rejects_locations_beyond_the_attribute_table() {
    let (mut p, _, mut log) = blank();
    p.rvs.num_attribs = 2;
    p.rvs.attribs[0].location = 16;
    p.rvs.attribs[1].location = 3;
    util::set_name(&mut p.rvs.attribs[0].name, b"a");
    util::set_name(&mut p.rvs.attribs[1].name, b"b");
    util::set_name(&mut p.attrib_binds[0].name, b"\x03"); /* what the emulated read finds for location 16 */
    p.num_attrib_binds = 1;
    assert_eq!(
        build_attrib_indices(&mut p, &[], &ExplicitAttribs::NONE, &mut log),
        -1,
        "location 16 has no attribute index"
    );
    let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
    assert!(text.contains("location") && !text.contains("same index"), "{text}");
}
