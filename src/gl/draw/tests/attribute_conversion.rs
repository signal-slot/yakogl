// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! attribute conversion.

use super::*;

#[test]
fn attrib_type_size_is_the_gl_type_width() {
    assert_eq!(attrib_type_size(GL_BYTE), 1);
    assert_eq!(attrib_type_size(GL_UNSIGNED_BYTE), 1);
    assert_eq!(attrib_type_size(GL_SHORT), 2);
    assert_eq!(attrib_type_size(GL_UNSIGNED_SHORT), 2);
    assert_eq!(attrib_type_size(GL_INT), 4);
    assert_eq!(attrib_type_size(GL_UNSIGNED_INT), 4);
    assert_eq!(attrib_type_size(GL_FLOAT), 4);
    assert_eq!(attrib_type_size(GL_FIXED), 4);
}

#[test]
fn attrib_component_float_passes_the_bits_through() {
    for f in [0.0f32, -0.0, 1.5, -123.25, f32::MAX, f32::MIN_POSITIVE, f32::INFINITY] {
        assert_eq!(attrib_component(&f.to_ne_bytes(), GL_FLOAT, 0, false), f.to_bits());
    }
    let nan = 0x7fc1_2345u32; /* a NaN payload must survive too */
    assert_eq!(attrib_component(&nan.to_ne_bytes(), GL_FLOAT, 0, false), nan);
}

#[test]
fn attrib_component_unsigned_byte_unnormalized_is_the_value() {
    assert_eq!(comp(&[0], GL_UNSIGNED_BYTE, false), 0.0);
    assert_eq!(comp(&[200], GL_UNSIGNED_BYTE, false), 200.0);
    assert_eq!(comp(&[255], GL_UNSIGNED_BYTE, false), 255.0);
}

#[test]
fn attrib_component_unsigned_byte_normalized_divides_by_255() {
    assert_eq!(comp(&[0], GL_UNSIGNED_BYTE, true), 0.0);
    assert_eq!(comp(&[255], GL_UNSIGNED_BYTE, true), 1.0);
    assert_eq!(comp(&[51], GL_UNSIGNED_BYTE, true), 51.0 / 255.0);
    assert_eq!(comp(&[128], GL_UNSIGNED_BYTE, true), 128.0 / 255.0);
}

#[test]
fn attrib_component_byte_unnormalized_is_sign_extended() {
    assert_eq!(comp(&[0x7f], GL_BYTE, false), 127.0);
    assert_eq!(comp(&[0xff], GL_BYTE, false), -1.0);
    assert_eq!(comp(&[0x80], GL_BYTE, false), -128.0);
}

#[test]
fn attrib_component_byte_normalized_follows_es3_and_clamps_the_minimum() {
    /* ES 3.0 2.1.6.1: f = max(c / (2^(b-1) - 1), -1) */
    assert_eq!(comp(&[127], GL_BYTE, true), 1.0);
    assert_eq!(comp(&[0], GL_BYTE, true), 0.0);
    assert_eq!(comp(&[64], GL_BYTE, true), 64.0 / 127.0);
    assert_eq!(comp(&[(-127i8) as u8], GL_BYTE, true), -1.0);
    assert_eq!(comp(&[(-128i8) as u8], GL_BYTE, true), -1.0);
    assert_eq!(comp(&[(-1i8) as u8], GL_BYTE, true), -1.0 / 127.0);
}

#[test]
fn attrib_component_short_unnormalized_is_sign_extended() {
    assert_eq!(comp(&(-3i16).to_ne_bytes(), GL_SHORT, false), -3.0);
    assert_eq!(comp(&i16::MAX.to_ne_bytes(), GL_SHORT, false), 32767.0);
    assert_eq!(comp(&i16::MIN.to_ne_bytes(), GL_SHORT, false), -32768.0);
}

#[test]
fn attrib_component_short_normalized_follows_es3_and_clamps_the_minimum() {
    assert_eq!(comp(&i16::MAX.to_ne_bytes(), GL_SHORT, true), 1.0);
    assert_eq!(comp(&(-32767i16).to_ne_bytes(), GL_SHORT, true), -1.0);
    assert_eq!(comp(&i16::MIN.to_ne_bytes(), GL_SHORT, true), -1.0);
    assert_eq!(comp(&16384i16.to_ne_bytes(), GL_SHORT, true), 16384.0 / 32767.0);
    assert_eq!(comp(&0i16.to_ne_bytes(), GL_SHORT, true), 0.0);
}

#[test]
fn attrib_component_unsigned_short() {
    assert_eq!(comp(&65535u16.to_ne_bytes(), GL_UNSIGNED_SHORT, false), 65535.0);
    assert_eq!(comp(&65535u16.to_ne_bytes(), GL_UNSIGNED_SHORT, true), 1.0);
    assert_eq!(comp(&0u16.to_ne_bytes(), GL_UNSIGNED_SHORT, true), 0.0);
    assert_eq!(comp(&13107u16.to_ne_bytes(), GL_UNSIGNED_SHORT, true), 13107.0 / 65535.0);
}

#[test]
fn attrib_component_fixed_is_16_16() {
    assert_eq!(comp(&0x0001_8000i32.to_ne_bytes(), GL_FIXED, false), 1.5);
    assert_eq!(comp(&(-0x0002_4000i32).to_ne_bytes(), GL_FIXED, false), -2.25);
    assert_eq!(comp(&1i32.to_ne_bytes(), GL_FIXED, false), 1.0 / 65536.0);
    /* normalisation does not apply to GL_FIXED */
    assert_eq!(comp(&0x0001_0000i32.to_ne_bytes(), GL_FIXED, true), 1.0);
}

#[test]
fn attrib_component_int_of_a_float_attribute_is_converted_to_float() {
    /* ES 3.0 2.9: VertexAttribPointer data is "converted directly to
     * floating-point" (or normalised); only VertexAttribIPointer keeps integers. */
    assert_eq!(comp(&7i32.to_ne_bytes(), GL_INT, false), 7.0);
    assert_eq!(comp(&(-7i32).to_ne_bytes(), GL_INT, false), -7.0);
    assert_eq!(comp(&7u32.to_ne_bytes(), GL_UNSIGNED_INT, false), 7.0);
    assert_eq!(comp(&i32::MAX.to_ne_bytes(), GL_INT, true), 1.0);
    assert_eq!(comp(&u32::MAX.to_ne_bytes(), GL_UNSIGNED_INT, true), 1.0);
}

#[test]
fn attrib_component_integer_attribute_is_widened_not_converted() {
    assert_eq!(attrib_component(&[0xfe], GL_BYTE, 0, true), (-2i32) as u32);
    assert_eq!(attrib_component(&[0xfe], GL_UNSIGNED_BYTE, 0, true), 254);
    assert_eq!(attrib_component(&(-300i16).to_ne_bytes(), GL_SHORT, 0, true), (-300i32) as u32);
    assert_eq!(attrib_component(&65000u16.to_ne_bytes(), GL_UNSIGNED_SHORT, 0, true), 65000);
    assert_eq!(attrib_component(&(-70000i32).to_ne_bytes(), GL_INT, 0, true), (-70000i32) as u32);
    assert_eq!(attrib_component(&0xdead_beefu32.to_ne_bytes(), GL_UNSIGNED_INT, 0, true), 0xdead_beef);
}

#[test]
fn attrib_component_integer_attribute_ignores_normalized() {
    assert_eq!(attrib_component(&[255], GL_UNSIGNED_BYTE, 1, true), 255);
}

#[test]
fn attrib_row_fills_missing_components_with_0_0_0_1() {
    let ga = attrib(GL_FLOAT, 2, false, false);
    let src: Vec<u8> = [3.0f32, -4.0].iter().flat_map(|f| f.to_ne_bytes()).collect();
    assert_eq!(attrib_row(&src, &ga, 2, 4, 4), [3.0f32, -4.0, 0.0, 1.0].map(f32::to_bits));
    /* a vec3 input: z defaults to 0, there is no w */
    assert_eq!(attrib_row(&src, &ga, 2, 4, 3), [3.0f32.to_bits(), (-4.0f32).to_bits(), 0, 0]);
}

#[test]
fn attrib_row_single_component_array_into_vec4() {
    let ga = attrib(GL_UNSIGNED_BYTE, 1, true, false);
    assert_eq!(attrib_row(&[255], &ga, 1, 1, 4), [1.0f32, 0.0, 0.0, 1.0].map(f32::to_bits));
}

#[test]
fn attrib_row_drops_components_the_input_does_not_read() {
    let ga = attrib(GL_UNSIGNED_BYTE, 4, false, false);
    assert_eq!(attrib_row(&[1, 2, 3, 4], &ga, 4, 1, 2), [1.0f32.to_bits(), 2.0f32.to_bits(), 0, 0]);
}

#[test]
fn attrib_row_steps_by_the_type_size() {
    let ga = attrib(GL_SHORT, 3, false, false);
    let src: Vec<u8> = [10i16, -20, 30].iter().flat_map(|v| v.to_ne_bytes()).collect();
    assert_eq!(attrib_row(&src, &ga, 3, 2, 4), [10.0f32, -20.0, 30.0, 1.0].map(f32::to_bits));
}

#[test]
fn dword_bytes_is_the_native_byte_image() {
    assert_eq!(dword_bytes(&[1.0f32]), &1.0f32.to_ne_bytes()[..]);
    assert_eq!(dword_bytes(&[0x0403_0201u32, 0x0807_0605]).len(), 8);
    assert_eq!(dword_bytes::<u32>(&[]).len(), 0);
}
