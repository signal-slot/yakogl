// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pure helpers.

use super::*;

#[test]
fn parse_ulong_reads_leading_digits() {
    assert_eq!(parse_ulong(b"0"), 0);
    assert_eq!(parse_ulong(b"12].x"), 12);
    assert_eq!(parse_ulong(b"007"), 7);
    assert_eq!(parse_ulong(b""), 0);
    assert_eq!(parse_ulong(b"x1"), 0);
}

#[test]
fn parse_ulong_saturates_like_strtoul() {
    assert_eq!(parse_ulong(b"99999999999999999999999999999999]"), c_ulong::MAX);
}

#[test]
fn float_and_int_type_classes() {
    for t in [GL_FLOAT, GL_FLOAT_VEC2, GL_FLOAT_VEC3, GL_FLOAT_VEC4, GL_FLOAT_MAT2, GL_FLOAT_MAT3, GL_FLOAT_MAT4] {
        assert!(is_float_type(t as u16) && !is_int_type(t as u16), "{t:#x}");
    }
    for t in [
        GL_INT,
        GL_INT_VEC2,
        GL_INT_VEC3,
        GL_INT_VEC4,
        GL_BOOL,
        GL_BOOL_VEC2,
        GL_BOOL_VEC3,
        GL_BOOL_VEC4,
        GL_SAMPLER_2D,
        GL_SAMPLER_CUBE,
    ] {
        assert!(is_int_type(t as u16) && !is_float_type(t as u16), "{t:#x}");
    }
    for t in [0, GL_UNSIGNED_BYTE, GL_TEXTURE_2D] {
        assert!(!is_int_type(t as u16) && !is_float_type(t as u16), "{t:#x}");
    }
}

#[test]
fn store_dwords_copies_bit_patterns() {
    let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
    /* a NaN payload and an integer pattern must survive */
    store_dwords(&mut block, 3, 2, &[0xffff_ffff, 0x8000_0001]);
    assert_eq!(block[3].to_bits(), 0xffff_ffff);
    assert_eq!(block[4].to_bits(), 0x8000_0001);
    assert_eq!((block[2], block[5]), (0.0, 0.0));
}

#[test]
fn store_dwords_skips_a_stage_without_the_uniform() {
    let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
    store_dwords(&mut block, -1, 1, &[1]);
    assert!(block.iter().all(|f| f.to_bits() == 0));
}

#[test]
fn store_dwords_refuses_to_leave_the_block() {
    let mut block = [0.0f32; MAX_UNIFORM_DWORDS];
    let last = MAX_UNIFORM_DWORDS as i32 - 2;
    store_dwords(&mut block, last, 2, &[1, 2]);
    assert_eq!(block[MAX_UNIFORM_DWORDS - 1].to_bits(), 2, "ending exactly at the block's end fits");
    store_dwords(&mut block, last + 1, 2, &[7, 7]);
    assert_eq!(block[MAX_UNIFORM_DWORDS - 1].to_bits(), 2, "nothing is written, not even the part that fits");
    store_dwords(&mut block, i32::MAX, 2, &[7, 7]);
}

#[test]
fn element_off_keeps_absent_stages_absent() {
    assert_eq!(element_off(10, 8), 18);
    assert_eq!(element_off(0, 0), 0);
    assert_eq!(element_off(-1, 8), -1);
}

#[test]
fn write_log_truncates_with_a_nul() {
    let mut log = [0x55u8; INFO_LOG_SIZE];
    write_log(&mut log, format_args!("{}", "y".repeat(400)));
    assert_eq!(log_text(&log).len(), INFO_LOG_SIZE - 1);
    write_log(&mut log, format_args!("short {}", 5));
    assert_eq!(log_text(&log), b"short 5");
}

#[test]
fn build_locations_numbers_vs_uniforms_first_and_merges_shared_names() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![uni("a", 0, 4, GL_FLOAT_VEC4, 1), uni("shared", 4, 2, GL_FLOAT_VEC2, 1)]);
    set_table(
        &mut p.rfs,
        std::vec![uni("b", 0, 1, GL_FLOAT, 1), uni("shared", 9, 2, GL_FLOAT_VEC2, 1), sampler("s", 2)],
    );
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert_eq!(tab.count, 4);
    let got: Vec<_> = tab.u[..4]
        .iter()
        .map(|l| (util::name_bytes(&location_ref(&p, l).name).to_vec(), l.vs_off, l.fs_off, l.fs_sampler))
        .collect();
    assert_eq!(
        got,
        [
            (b"a".to_vec(), 0, -1, false),
            (b"shared".to_vec(), 4, 9, false),
            (b"b".to_vec(), -1, 0, false),
            (b"s".to_vec(), -1, -1, true),
        ]
    );
    assert_eq!(location_ref(&p, &tab.u[3]).binding, 2);
}

#[test]
fn build_locations_rejects_a_uniform_with_two_types() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![uni("u_x", 0, 4, GL_FLOAT_VEC4, 1)]);
    set_table(&mut p.rfs, std::vec![uni("u_x", 0, 4, GL_INT_VEC4, 1)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
    let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
    assert!(text.contains("'u_x'") && text.contains("different types"), "{text}");
}

#[test]
fn build_locations_rejects_a_uniform_with_two_sizes() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rvs, std::vec![uni("arr", 0, 4, GL_FLOAT, 4)]);
    set_table(&mut p.rfs, std::vec![uni("arr", 0, 8, GL_FLOAT, 8)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
    assert!(!log_text(&log).is_empty());
}

/// The table takes every uniform two full stage blocks can hold: one
/// location per dword is the most a program can need (#7106: the byte it
/// used to be refused Qt Quick 3D's PrincipledMaterial at 453).
#[test]
fn build_locations_takes_one_location_per_dword_of_both_blocks() {
    let (mut p, mut tab, mut log) = blank();
    let names = |prefix: &str, n: usize| -> Vec<ShcUniform> {
        (0..n).map(|i| uni(&std::format!("{prefix}{i}"), i as u16, 1, GL_FLOAT, 1)).collect()
    };
    set_table(&mut p.rvs, names("v", 300));
    set_table(&mut p.rfs, names("f", 453));
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert_eq!(tab.count, 753);
    assert_eq!(location_ref(&p, &tab.u[752]).dword_off, 452, "the last FS row, past index 255");

    set_table(&mut p.rvs, names("v", MAX_UNIFORM_DWORDS));
    set_table(&mut p.rfs, names("f", MAX_UNIFORM_DWORDS));
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0, "{}", Bytes(log_text(&log)));
    assert_eq!(tab.count as usize, 2 * MAX_UNIFORM_DWORDS);
}

#[test]
fn build_locations_rejects_a_sampler_binding_beyond_the_sampler_count() {
    let (mut p, mut tab, mut log) = blank();
    set_table(&mut p.rfs, std::vec![sampler("ok", CAP_SAMPLERS as u8 - 1)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    set_table(&mut p.rfs, std::vec![sampler("far", CAP_SAMPLERS as u8)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), -1);
    let text = String::from_utf8(log_text(&log).to_vec()).unwrap();
    assert!(text.contains("'far'") && text.contains(&std::format!("binding {CAP_SAMPLERS}")), "{text}");
}

#[test]
fn build_locations_resets_the_sampler_units() {
    let (mut p, mut tab, mut log) = blank();
    p.fs_sampler_unit = [5; CAP_SAMPLERS];
    set_table(&mut p.rfs, std::vec![sampler("s", 0)]);
    assert_eq!(build_locations(&mut p, &mut tab, &mut log), 0);
    assert_eq!(p.fs_sampler_unit, [0; CAP_SAMPLERS]);
}
