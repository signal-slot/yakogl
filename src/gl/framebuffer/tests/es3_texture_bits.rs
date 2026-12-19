// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! es3_texture_bits, the narrow classes 30-39.

use super::*;

#[cfg(not(feature = "report-es2"))]
fn narrow_bits(internalformat: GLenum, texfmt: u8) -> AttachmentBits {
    let (_, e) = crate::gl::es3_formats::find(internalformat).expect("a sized ES 3.0 format");
    es3_texture_bits(e, texfmt)
}

#[cfg(not(feature = "report-es2"))]
fn assert_narrow(internalformat: GLenum, texfmt: u8, rgba: [GLint; 4], ct: GLenum) {
    let b = narrow_bits(internalformat, texfmt);
    assert_eq!(b.rgba, rgba, "sizes of class {texfmt}");
    assert_eq!(b.component_type, ct, "component type of class {texfmt}");
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn texture_bits_narrow_snorm_classes() {
    assert_narrow(0x8F94, backend::GLES_TEXFMT_R8_SNORM, [8, 0, 0, 0], GL_SIGNED_NORMALIZED);
    assert_narrow(0x8F95, backend::GLES_TEXFMT_RG8_SNORM, [8, 8, 0, 0], GL_SIGNED_NORMALIZED);
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn texture_bits_narrow_8bit_integer_classes() {
    assert_narrow(0x8232, backend::GLES_TEXFMT_R8UI, [8, 0, 0, 0], GL_UNSIGNED_INT);
    assert_narrow(0x8231, backend::GLES_TEXFMT_R8I, [8, 0, 0, 0], GL_INT);
    assert_narrow(0x8238, backend::GLES_TEXFMT_RG8UI, [8, 8, 0, 0], GL_UNSIGNED_INT);
    assert_narrow(0x8237, backend::GLES_TEXFMT_RG8I, [8, 8, 0, 0], GL_INT);
}

#[cfg(not(feature = "report-es2"))]
#[test]
fn texture_bits_narrow_16bit_integer_classes() {
    assert_narrow(0x8234, backend::GLES_TEXFMT_R16UI, [16, 0, 0, 0], GL_UNSIGNED_INT);
    assert_narrow(0x8233, backend::GLES_TEXFMT_R16I, [16, 0, 0, 0], GL_INT);
    assert_narrow(0x823A, backend::GLES_TEXFMT_RG16UI, [16, 16, 0, 0], GL_UNSIGNED_INT);
    assert_narrow(0x8239, backend::GLES_TEXFMT_RG16I, [16, 16, 0, 0], GL_INT);
}
