// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the uniform budget (GLSL ES 1.00 Appendix A 7; check_uniform_packing).

use super::*;

/// Run the uniform budget on two hand-built stages; the log text on a
/// refusal.
fn packing_check(vs: Vec<ShcUniform>, fs: Vec<ShcUniform>) -> Result<(), String> {
    let (mut p, _, mut log) = blank();
    set_table(&mut p.rvs, vs);
    set_table(&mut p.rfs, fs);
    check_uniform_packing(&p.rvs, &p.rfs, &mut log).map_err(|()| String::from_utf8(log_text(&log).to_vec()).unwrap())
}

/// `rows` vec4s in arrays of at most 255 elements.
fn vec4_rows(rows: usize) -> Vec<ShcUniform> {
    (0..rows.div_ceil(255))
        .map(|k| {
            let n = (rows - k * 255).min(255);
            uni(&std::format!("v{k}"), 0, (4 * n) as u16, GL_FLOAT_VEC4, n as u16)
        })
        .collect()
}

const VS_ROWS: usize = context::MAX_VERTEX_UNIFORM_VECTORS;
const FS_ROWS: usize = context::MAX_FRAGMENT_UNIFORM_VECTORS;

#[test]
fn uniforms_that_fill_each_stage_exactly_link() {
    assert_eq!(packing_check(vec4_rows(VS_ROWS), vec4_rows(FS_ROWS)), Ok(()));
}

#[test]
fn one_uniform_over_the_vertex_limit_fails_the_link() {
    let mut vs = vec4_rows(VS_ROWS);
    vs.push(uni("one_more", 0, 1, GL_FLOAT, 1));
    assert_eq!(packing_check(vs, std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
}

#[test]
fn one_uniform_over_the_fragment_limit_fails_the_link() {
    let mut fs = vec4_rows(FS_ROWS);
    fs.push(uni("one_more", 0, 2, GL_BOOL_VEC2, 1));
    assert_eq!(packing_check(std::vec![], fs), Err(over("fragment", "MAX_FRAGMENT_UNIFORM_VECTORS", FS_ROWS)));
}

/// Appendix A's mat3 rule: three columns of three rows each, the fourth
/// column left to the floats. mat3[128] takes all 384 rows' x..z and two
/// float arrays fill w; one float more has no cell.
#[test]
fn a_mat3_array_leaves_the_w_column_to_float_arrays() {
    assert_eq!(VS_ROWS, 384, "the vectors below are written for 384 rows");
    let mut vs = std::vec![
        uni("m", 0, 128 * 12, GL_FLOAT_MAT3, 128),
        uni("f", 0, 255, GL_FLOAT, 255),
        uni("g", 0, 129, GL_FLOAT, 129),
    ];
    assert_eq!(packing_check(vs.clone(), std::vec![]), Ok(()));
    vs.push(uni("h", 0, 1, GL_FLOAT, 1));
    assert_eq!(packing_check(vs, std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
}

/// Appendix A: "Elements of an array must be in different rows", so the
/// last row of a grid takes four floats but not a float[4]; a table's
/// flattened struct-array member (`s[0].f`, `inner` 1 of 4) is four
/// variables of one element, not one array of four.
#[test]
fn an_array_takes_a_row_per_element_and_a_flattened_member_does_not() {
    let mut vs = vec4_rows(VS_ROWS - 1);
    vs.push(uni("f", 0, 4, GL_FLOAT, 4));
    assert_eq!(packing_check(vs.clone(), std::vec![]), Err(over("vertex", "MAX_VERTEX_UNIFORM_VECTORS", VS_ROWS)));
    vs.pop();
    let mut member = uni("s[0].f", 0, 4, GL_FLOAT, 4);
    member.inner = 1;
    vs.push(member);
    assert_eq!(packing_check(vs, std::vec![]), Ok(()));
}

/// A sampler takes a texture unit, not uniform storage (counted by
/// check_sampler_counts).
#[test]
fn samplers_take_no_uniform_rows() {
    let mut fs = vec4_rows(FS_ROWS);
    fs.push(samplers("s", 0, 4));
    assert_eq!(packing_check(std::vec![], fs), Ok(()));
}
