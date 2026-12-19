// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the sync to upstream e6c449c.

use super::*;

#[test]
fn a_uniform_under_either_stages_struct_instance_name_is_one_location() {
    /* upstream e0e804c: Qt Quick 3D's shaders declare their uniform block
     * as a struct instance the SPIR-V translation numbers per shader. */
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![uni("_69.qt_mvp", 0, 16, GL_FLOAT_MAT4, 1)]);
    set_table(&mut p.rfs, std::vec![uni("_661.qt_mvp", 0, 16, GL_FLOAT_MAT4, 1)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert_eq!(tab.count, 1, "one uniform, not two");
    assert_eq!((tab.u[0].vs_off, tab.u[0].fs_off), (0, 0));
    /* either name finds it, and so does the bare one */
    let locs = &tab.u[..tab.count as usize];
    for n in [&b"_69.qt_mvp"[..], b"_661.qt_mvp", b"qt_mvp"] {
        assert_eq!(find_location(&p, locs, n).map(|(i, _)| i), Some(0), "{}", Bytes(n));
    }
}

#[test]
fn only_a_leading_underscore_digits_dot_counts_as_a_struct_instance() {
    assert_eq!(uniform_after_instance(b"_69.color"), b"color");
    assert_eq!(uniform_after_instance(b"light.color"), b"light.color");
    assert_eq!(uniform_after_instance(b"_x.color"), b"_x.color");
    assert_eq!(uniform_after_instance(b"_69color"), b"_69color");
    assert_eq!(uniform_after_instance(b"color"), b"color");
    assert!(!uniform_name_eq(b"light.color", b"fog.color"));
    assert!(uniform_name_eq(b"_1.a", b"_22.a"));
}

#[test]
fn a_vertex_stage_sampler_keeps_its_own_unit() {
    /* upstream 0a57cc6: the unit a glUniform1i names for a vertex-only
     * sampler used to be dropped at link time. */
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![sampler("boneTex", 2)]);
    set_table(&mut p.rfs, std::vec![sampler("baseColor", 0)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    let vs_loc = tab.u[..tab.count as usize]
        .iter()
        .position(|l| util::name_bytes(&location_ref(&p, l).name) == b"boneTex")
        .expect("the vertex sampler has a location");
    assert_eq!(tab.u[vs_loc].vs_binding1, 3, "binding 2 plus one");
    assert!(!tab.u[vs_loc].fs_sampler);
}

#[test]
fn a_vertex_sampler_binding_beyond_the_sampler_count_fails_the_link() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![sampler("far", CAP_SAMPLERS as u8)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
    let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
    assert!(text.contains("'far'"), "{text}");
}
