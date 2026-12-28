// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP): the texture descriptor of every ES 3.0 storage class
//! and integer samplers (item formats-gc, docs/es3/gc-formats.md).
//!
//! - [`ROWS`], the table docs/es3/gc-formats.md section 2 explains: one row
//!   per `GLES_TEXFMT_*` class of src/core/backend.rs, each with a Mesa
//!   citation, and each row's TE format, swizzle, CONFIG2 sign bit,
//!   INT_FILTER and mask column equal to what the back end writes
//!   (`vivante::texture::{gc_texfmt, format_words}`) and to the rnndb
//!   header's values, read by name (driver/src/vivante/hw/common_3d.xml.h),
//!   so a wrong constant in src/vivante/regs.rs fails.
//! - The binding-dependent bits of the same words (no alpha, depth as
//!   luminance, a PE-order texture, a 2D array).
//! - The online compiler: an `isampler*` / `usampler*` look-up is the float
//!   look-up of its shape, the integers left unconverted, as Mesa's etnaviv
//!   emits it, an offset look-up included.
//!
//! What it cannot see: the GPU. The eight decoded classes, the two
//! compressed sRGB ETC2 classes and the three 128-bit classes (two planes)
//! are in `GC_SAMPLED_TEXFMTS` (src/core/backend.rs; the doc's `in mask` column).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante --test es3_formats_gc
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_formats_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", not(feature = "report-es2")))]

use yakogl::backend::*;
use yakogl::vivante::regs::*;
use yakogl::vivante::texture::{format_words, gc_texfmt, is_wide128, wide128_plane_format};

/* Compiled in, so the test binary (and the check's test cache, keyed on it)
 * changes with each of them. */
const COMMON_3D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/driver/src/vivante/hw/common_3d.xml.h"));
const BACKEND_RS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/core/backend.rs"));

/// The value of `#define <name>` in the vendored common_3d.xml.h.
fn rnndb(name: &str) -> u32 {
    let line = COMMON_3D
        .lines()
        .find(|l| l.starts_with("#define") && l.split_whitespace().nth(1) == Some(name))
        .unwrap_or_else(|| panic!("{name} is in common_3d.xml.h"));
    let v = line.split_whitespace().nth(2).expect("a value");
    u32::from_str_radix(v.trim_start_matches("0x"), 16).expect("hex")
}

/// Every storage class by name.
const CLASSES: [(&str, u8); 44] = [
    ("GLES_TEXFMT_RGBA8", GLES_TEXFMT_RGBA8),
    ("GLES_TEXFMT_ETC2_RGB", GLES_TEXFMT_ETC2_RGB),
    ("GLES_TEXFMT_ETC2_RGBA", GLES_TEXFMT_ETC2_RGBA),
    ("GLES_TEXFMT_ETC2_RGB_PT", GLES_TEXFMT_ETC2_RGB_PT),
    ("GLES_TEXFMT_RGB565", GLES_TEXFMT_RGB565),
    ("GLES_TEXFMT_RGBA16F", GLES_TEXFMT_RGBA16F),
    ("GLES_TEXFMT_R16F", GLES_TEXFMT_R16F),
    ("GLES_TEXFMT_R32F", GLES_TEXFMT_R32F),
    ("GLES_TEXFMT_L8", GLES_TEXFMT_L8),
    ("GLES_TEXFMT_A8", GLES_TEXFMT_A8),
    ("GLES_TEXFMT_LA8", GLES_TEXFMT_LA8),
    ("GLES_TEXFMT_R11G11B10F", GLES_TEXFMT_R11G11B10F),
    ("GLES_TEXFMT_RGB9E5", GLES_TEXFMT_RGB9E5),
    ("GLES_TEXFMT_RGB10A2", GLES_TEXFMT_RGB10A2),
    ("GLES_TEXFMT_RGB10A2UI", GLES_TEXFMT_RGB10A2UI),
    ("GLES_TEXFMT_RGBA8_SNORM", GLES_TEXFMT_RGBA8_SNORM),
    ("GLES_TEXFMT_RGBA8UI", GLES_TEXFMT_RGBA8UI),
    ("GLES_TEXFMT_RGBA8I", GLES_TEXFMT_RGBA8I),
    ("GLES_TEXFMT_RGBA16UI", GLES_TEXFMT_RGBA16UI),
    ("GLES_TEXFMT_RGBA16I", GLES_TEXFMT_RGBA16I),
    ("GLES_TEXFMT_RGBA32UI", GLES_TEXFMT_RGBA32UI),
    ("GLES_TEXFMT_RGBA32I", GLES_TEXFMT_RGBA32I),
    ("GLES_TEXFMT_RGBA32F", GLES_TEXFMT_RGBA32F),
    ("GLES_TEXFMT_SRGB8_A8", GLES_TEXFMT_SRGB8_A8),
    ("GLES_TEXFMT_ETC2_SRGB_RGB", GLES_TEXFMT_ETC2_SRGB_RGB),
    ("GLES_TEXFMT_ETC2_SRGB_RGBA", GLES_TEXFMT_ETC2_SRGB_RGBA),
    ("GLES_TEXFMT_R32UI", GLES_TEXFMT_R32UI),
    ("GLES_TEXFMT_R32I", GLES_TEXFMT_R32I),
    ("GLES_TEXFMT_RG32UI", GLES_TEXFMT_RG32UI),
    ("GLES_TEXFMT_RG32I", GLES_TEXFMT_RG32I),
    ("GLES_TEXFMT_R8_SNORM", GLES_TEXFMT_R8_SNORM),
    ("GLES_TEXFMT_RG8_SNORM", GLES_TEXFMT_RG8_SNORM),
    ("GLES_TEXFMT_R8UI", GLES_TEXFMT_R8UI),
    ("GLES_TEXFMT_R8I", GLES_TEXFMT_R8I),
    ("GLES_TEXFMT_RG8UI", GLES_TEXFMT_RG8UI),
    ("GLES_TEXFMT_RG8I", GLES_TEXFMT_RG8I),
    ("GLES_TEXFMT_R16UI", GLES_TEXFMT_R16UI),
    ("GLES_TEXFMT_R16I", GLES_TEXFMT_R16I),
    ("GLES_TEXFMT_RG16UI", GLES_TEXFMT_RG16UI),
    ("GLES_TEXFMT_RG16I", GLES_TEXFMT_RG16I),
    ("GLES_TEXFMT_R8", GLES_TEXFMT_R8),
    ("GLES_TEXFMT_RG8", GLES_TEXFMT_RG8),
    ("GLES_TEXFMT_D24S8", GLES_TEXFMT_D24S8),
    ("GLES_TEXFMT_Z24X8", GLES_TEXFMT_Z24X8),
];

/// One row of [`ROWS`].
struct Row {
    class: String,
    te: String,
    swizzle: String,
    config2: String,
    int_filter: String,
    in_mask: String,
    mesa: String,
}

/// One row per storage class: the class, its TE format (rnndb name, `none`
/// for a class the TE does not decode), swizzle, CONFIG2 sign bit,
/// INT_FILTER, whether it is in `GC_SAMPLED_TEXFMTS`, and the Mesa
/// citation the row comes from (`F:` etnaviv_format.c, `D:`/`X:` as
/// docs/es3/gc-formats.md section 2 names them).
const ROWS: [(&str, &str, &str, &str, &str, &str, &str); 44] = [
    ("GLES_TEXFMT_RGBA8", "TEXTURE_FORMAT_A8B8G8R8", "RGBA", "-", "yes", "yes", "`F:155,164`; `X:52`"),
    ("GLES_TEXFMT_ETC2_RGB", "TEXTURE_FORMAT_EXT_NONE", "RGB1", "-", "yes", "no (block)", "`F:237,244`; `X:65-67`"),
    ("GLES_TEXFMT_ETC2_RGBA", "TEXTURE_FORMAT_EXT_RGBA8_ETC2_EAC", "RGBA", "-", "yes", "no (block)", "`F:246`; `X:68`"),
    (
        "GLES_TEXFMT_ETC2_RGB_PT",
        "TEXTURE_FORMAT_EXT_RGB8_PUNCHTHROUGH_ALPHA1_ETC2",
        "RGBA",
        "-",
        "yes",
        "no (block)",
        "`F:245`; `X:67`",
    ),
    ("GLES_TEXFMT_ETC2_SRGB_RGB", "TEXTURE_FORMAT_EXT_NONE", "RGB1", "-", "no", "yes", "`F:244`, `F:278`; `X:66`"),
    (
        "GLES_TEXFMT_ETC2_SRGB_RGBA",
        "TEXTURE_FORMAT_EXT_RGBA8_ETC2_EAC",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:246`, `F:278`; `X:68`",
    ),
    ("GLES_TEXFMT_RGB565", "TEXTURE_FORMAT_R5G6B5", "RGBA", "-", "yes", "yes", "`F:114`; `X:54`"),
    (
        "GLES_TEXFMT_RGBA16F",
        "TEXTURE_FORMAT_EXT_A16B16G16R16F",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:205`; `S:419-421`; `X:75`",
    ),
    ("GLES_TEXFMT_R16F", "TEXTURE_FORMAT_EXT_R16F", "RGBA", "-", "no", "yes", "`F:106`; `X:73`"),
    ("GLES_TEXFMT_R32F", "TEXTURE_FORMAT_EXT_R32F", "RGBA", "-", "no", "yes", "`F:140`; `X:76`"),
    ("GLES_TEXFMT_L8", "TEXTURE_FORMAT_L8", "RGBA", "-", "yes", "yes", "`F:96,88`; `X:45`"),
    ("GLES_TEXFMT_A8", "TEXTURE_FORMAT_A8", "RGBA", "-", "yes", "yes", "`F:95`; `X:44`"),
    ("GLES_TEXFMT_LA8", "TEXTURE_FORMAT_A8L8", "RGBA", "-", "yes", "yes", "`F:111`; `X:47`"),
    (
        "GLES_TEXFMT_R11G11B10F",
        "TEXTURE_FORMAT_EXT_B10G11R11F",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:187`; `S:419-421`; `X:91`",
    ),
    ("GLES_TEXFMT_RGB9E5", "TEXTURE_FORMAT_E5B9G9R9", "RGBA", "-", "no", "yes", "`F:186`; `S:419-421`; `X:64`"),
    ("GLES_TEXFMT_RGB10A2", "TEXTURE_FORMAT_EXT_A2B10G10R10", "RGBA", "-", "no", "yes", "`F:167`; `S:409-410`; `X:78`"),
    (
        "GLES_TEXFMT_RGB10A2UI",
        "TEXTURE_FORMAT_EXT_A2B10G10R10UI",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:170`; `S:419-421`; `X:92`",
    ),
    (
        "GLES_TEXFMT_RGBA8_SNORM",
        "TEXTURE_FORMAT_EXT_A8B8G8R8_SNORM",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:156`; `S:416-417`; `X:83`",
    ),
    ("GLES_TEXFMT_RGBA8UI", "TEXTURE_FORMAT_EXT_A8B8G8R8I", "RGBA", "-", "no", "yes", "`F:159`; `D:187-189`; `X:87`"),
    (
        "GLES_TEXFMT_RGBA8I",
        "TEXTURE_FORMAT_EXT_A8B8G8R8I",
        "RGBA",
        "SIGNED_INT8",
        "no",
        "yes",
        "`F:160`; `D:187-189`; `X:87,165`",
    ),
    (
        "GLES_TEXFMT_RGBA16UI",
        "TEXTURE_FORMAT_EXT_A16B16G16R16I",
        "RGBA",
        "-",
        "no",
        "yes",
        "`F:201`; `D:187-189`; `X:90`",
    ),
    (
        "GLES_TEXFMT_RGBA16I",
        "TEXTURE_FORMAT_EXT_A16B16G16R16I",
        "RGBA",
        "SIGNED_INT16",
        "no",
        "yes",
        "`F:202`; `D:187-189`; `X:90,166`",
    ),
    ("GLES_TEXFMT_RGBA32UI", "TEXTURE_FORMAT_EXT_G32R32I", "RGBA", "-", "no", "yes", "`F:229`; `S:423-429`; `X:96`"),
    ("GLES_TEXFMT_RGBA32I", "TEXTURE_FORMAT_EXT_G32R32I", "RGBA", "-", "no", "yes", "`F:230`; `S:423-429`; `X:96`"),
    ("GLES_TEXFMT_RGBA32F", "TEXTURE_FORMAT_EXT_G32R32F", "RGBA", "-", "no", "yes", "`F:233`; `S:423-429`; `X:77`"),
    ("GLES_TEXFMT_SRGB8_A8", "TEXTURE_FORMAT_A8B8G8R8", "RGBA", "-", "no", "yes", "`D:246-247`; `S:406-407`"),
    ("GLES_TEXFMT_R32UI", "TEXTURE_FORMAT_EXT_R32I", "RGBA", "-", "no", "yes", "`F:137,286-291`; `X:95`"),
    ("GLES_TEXFMT_R32I", "TEXTURE_FORMAT_EXT_R32I", "RGBA", "-", "no", "yes", "`F:136,286-291`; `X:95`"),
    ("GLES_TEXFMT_RG32UI", "TEXTURE_FORMAT_EXT_G32R32I", "RGBA", "-", "no", "yes", "`F:209,286-291`; `X:96`"),
    ("GLES_TEXFMT_RG32I", "TEXTURE_FORMAT_EXT_G32R32I", "RGBA", "-", "no", "yes", "`F:210,286-291`; `X:96`"),
    ("GLES_TEXFMT_R8_SNORM", "TEXTURE_FORMAT_EXT_R8_SNORM", "RGBA", "-", "no", "yes", "`F:89`; `X:80`"),
    ("GLES_TEXFMT_RG8_SNORM", "TEXTURE_FORMAT_EXT_G8R8_SNORM", "RGBA", "-", "no", "yes", "`F:119`; `X:81`"),
    ("GLES_TEXFMT_R8UI", "TEXTURE_FORMAT_EXT_R8I", "RGBA", "-", "no", "yes", "`F:90`; `X:85`"),
    (
        "GLES_TEXFMT_R8I",
        "TEXTURE_FORMAT_EXT_R8I",
        "RGBA",
        "SIGNED_INT8",
        "no",
        "yes",
        "`F:91`; `D:187-188`; `X:85,165`",
    ),
    ("GLES_TEXFMT_RG8UI", "TEXTURE_FORMAT_EXT_G8R8I", "RGBA", "-", "no", "yes", "`F:120`; `X:86`"),
    (
        "GLES_TEXFMT_RG8I",
        "TEXTURE_FORMAT_EXT_G8R8I",
        "RGBA",
        "SIGNED_INT8",
        "no",
        "yes",
        "`F:121`; `D:187-188`; `X:86,165`",
    ),
    ("GLES_TEXFMT_R16UI", "TEXTURE_FORMAT_EXT_R16I", "RGBA", "-", "no", "yes", "`F:102`; `X:88`"),
    (
        "GLES_TEXFMT_R16I",
        "TEXTURE_FORMAT_EXT_R16I",
        "RGBA",
        "SIGNED_INT16",
        "no",
        "yes",
        "`F:103`; `D:187-189`; `X:88,166`",
    ),
    ("GLES_TEXFMT_RG16UI", "TEXTURE_FORMAT_EXT_G16R16I", "RGBA", "-", "no", "yes", "`F:147`; `X:89`"),
    (
        "GLES_TEXFMT_RG16I",
        "TEXTURE_FORMAT_EXT_G16R16I",
        "RGBA",
        "SIGNED_INT16",
        "no",
        "yes",
        "`F:148`; `D:187-189`; `X:89,166`",
    ),
    /* GL_R8 / GL_RG8 held narrow on the PowerVR and the V3D (issue #29198);
     * the GC keeps them in RGBA8 (its mip levels do not scale with the texel
     * size), so their descriptor is not built: Mesa's would be L8 with G, B
     * -> 0 and EXT_G8R8 */
    ("GLES_TEXFMT_R8", "none", "-", "-", "-", "no", "`F:88`; `X:45`"),
    ("GLES_TEXFMT_RG8", "none", "-", "-", "-", "no", "`F:118`; `X:72`"),
    /* an owned depth texture's storage, never a binding's format */
    ("GLES_TEXFMT_D24S8", "none", "-", "-", "-", "no", "`F:180`"),
    /* a fixed-point depth's words in the Mali's arch-7 set alone: the GC
     * keeps those textures R32F */
    ("GLES_TEXFMT_Z24X8", "none", "-", "-", "-", "no", "`F:180`"),
];

fn rows() -> Vec<Row> {
    ROWS.iter()
        .map(|&(class, te, swizzle, config2, int_filter, in_mask, mesa)| Row {
            class: class.into(),
            te: te.into(),
            swizzle: swizzle.into(),
            config2: config2.into(),
            int_filter: int_filter.into(),
            in_mask: in_mask.into(),
            mesa: mesa.into(),
        })
        .collect()
}

fn id_of(class: &str) -> u8 {
    CLASSES.iter().find(|(n, _)| *n == class).unwrap_or_else(|| panic!("{class} is a storage class")).1
}

/// The four swizzle fields of CONFIG1 as letters.
fn swizzle_letters(config1: u32) -> String {
    [8, 12, 16, 20]
        .iter()
        .map(|s| match (config1 >> s) & 7 {
            0 => 'R',
            1 => 'G',
            2 => 'B',
            3 => 'A',
            4 => '0',
            5 => '1',
            x => panic!("swizzle {x}"),
        })
        .collect()
}

fn bind(format: u8) -> GlesTextureBind {
    GlesTextureBind { format, width: 4, height: 4, stride_texels: 4, mip_levels: 1, layers: 1, ..GlesTextureBind::ZERO }
}

/// src/core/backend.rs names exactly the classes above, and [`ROWS`] has one
/// row for each, with a Mesa citation.
#[test]
fn every_storage_class_has_one_row_with_a_mesa_citation() {
    let mut declared: Vec<&str> = BACKEND_RS
        .lines()
        .filter_map(|l| l.strip_prefix("pub const GLES_TEXFMT_"))
        .map(|rest| rest.split(':').next().unwrap())
        .collect();
    declared.sort_unstable();
    let mut known: Vec<&str> = CLASSES.iter().map(|(n, _)| n.trim_start_matches("GLES_TEXFMT_")).collect();
    known.sort_unstable();
    assert_eq!(declared, known, "src/core/backend.rs's GLES_TEXFMT_* classes are this test's");

    let rows = rows();
    for (name, _) in CLASSES {
        let n = rows.iter().filter(|r| r.class == name).count();
        assert_eq!(n, 1, "{name}: one row in ROWS");
    }
    assert_eq!(rows.len(), CLASSES.len(), "no row for anything else");
    for r in &rows {
        /* a cited Mesa file and line: `F:155`, `D:187-189`, ... */
        let cited = r.mesa.split('`').skip(1).step_by(2).any(|c| {
            c.split_once(':').is_some_and(|(f, l)| !f.is_empty() && l.starts_with(|ch: char| ch.is_ascii_digit()))
        });
        assert!(cited, "{}: a Mesa citation in `{}`", r.class, r.mesa);
    }
}

/// Each row's TE format, swizzle, CONFIG2 and INT_FILTER are the descriptor
/// words the back end builds, by the rnndb header's values; a 128-bit class's
/// row is the words of either of its two G32R32 planes (section 3).
#[test]
fn every_row_is_the_descriptor_the_back_end_builds() {
    for r in rows() {
        let id = id_of(&r.class);
        let f = if is_wide128(id) { wide128_plane_format(id).expect("a plane format") } else { gc_texfmt(id) };
        let name = &r.class;
        if r.te == "none" {
            assert!(!f.decoded, "{name}: no TE format, not decoded");
            continue;
        }
        assert!(f.decoded, "{name}: decoded");
        let v = rnndb(&r.te);
        if r.te.starts_with("TEXTURE_FORMAT_EXT_") {
            assert_eq!((f.format, f.format_ext), (0, v), "{name}: CONFIG1 FORMAT_EXT {}", r.te);
        } else {
            assert_eq!((f.format, f.format_ext), (v, 0), "{name}: CONFIG0 FORMAT {}", r.te);
        }
        let tiled = f.compressed || is_wide128(id);
        let [c0, c1, c2] = format_words(&bind(id), tiled);
        assert_eq!((c0 >> 13) & 0x1f, f.format, "{name}: CONFIG0 FORMAT field");
        assert_eq!(c1 & 0x3f, f.format_ext, "{name}: CONFIG1 FORMAT_EXT field");
        assert_eq!(c0 & 7, GC_TEX_TYPE_2D, "{name}: 2D");
        let addressing = (c0 >> 20) & 3;
        assert_eq!(addressing, if tiled { GC_TEX_ADDRESSING_TILED } else { GC_TEX_ADDRESSING_LINEAR }, "{name}");
        assert_eq!(swizzle_letters(c1), r.swizzle, "{name}: swizzle");
        let sign = if r.config2 == "-" { 0 } else { rnndb(&format!("TE_SAMPLER_CONFIG2_{}", r.config2)) };
        assert_eq!(c2, GC_TEXDESC_CONFIG2_BASE | sign, "{name}: CONFIG2 {}", r.config2);
        assert_eq!(f.config2, sign, "{name}");
        assert_eq!(f.int_filter, r.int_filter == "yes", "{name}: INT_FILTER {}", r.int_filter);
    }
}

/// The `in mask` column is GC_SAMPLED_TEXFMTS, and the mask holds no class
/// the descriptor cannot decode but the 128-bit ones, sampled as two planes.
#[test]
fn the_mask_column_is_gc_sampled_texfmts() {
    for r in rows() {
        let id = id_of(&r.class);
        let in_mask = GC_SAMPLED_TEXFMTS & gles_texfmt_bit(id) != 0;
        assert_eq!(in_mask, r.in_mask == "yes", "{}: in GC_SAMPLED_TEXFMTS", r.class);
        if in_mask {
            assert!(gc_texfmt(id).decoded || is_wide128(id), "{}: sampled, so decoded or two planes", r.class);
        }
    }
}

/// The compressed sRGB ETC2 classes are offered (item etc2-srgb-gc): both
/// are in GC_SAMPLED_TEXFMTS, as in the PowerVR's, and their words are the
/// linear twin's ETC2 block format (etnaviv_format.c:244, 246, 278), tiled,
/// without INT_FILTER (etnaviv_format.c:317-318); the sRGB decode is
/// SAMP_CTRL1's SRGB (etnaviv_texture_desc.c:246-247), set at the draw.
#[test]
fn the_compressed_srgb_etc2_classes_are_offered_as_their_linear_twins_blocks() {
    for (srgb, linear) in
        [(GLES_TEXFMT_ETC2_SRGB_RGB, GLES_TEXFMT_ETC2_RGB), (GLES_TEXFMT_ETC2_SRGB_RGBA, GLES_TEXFMT_ETC2_RGBA)]
    {
        assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(srgb), 0, "class {srgb}: in GC_SAMPLED_TEXFMTS");
        assert_ne!(PVR_SAMPLED_TEXFMTS & gles_texfmt_bit(srgb), 0, "class {srgb}: as on the PowerVR");
        let (f, l) = (gc_texfmt(srgb), gc_texfmt(linear));
        assert!(f.decoded && f.compressed, "class {srgb}: a decoded block format");
        assert_eq!((f.format, f.format_ext, f.config2), (l.format, l.format_ext, l.config2), "class {srgb}");
        assert!(!f.int_filter, "class {srgb}: no INT_FILTER for sRGB");
        assert_eq!(format_words(&bind(srgb), true), format_words(&bind(linear), true), "class {srgb}");
    }
    assert_eq!(gc_texfmt(GLES_TEXFMT_ETC2_SRGB_RGB).format_ext, GC_TEX_FORMAT_EXT_NONE);
    assert_eq!(gc_texfmt(GLES_TEXFMT_ETC2_SRGB_RGBA).format_ext, GC_TEX_FORMAT_EXT_RGBA8_ETC2_EAC);
}

/// The GL core's R32I/UI and RG32I/UI classes (26-29) are in the GC7000UL's
/// mask since gc-r32-flip: the four formats are stored natively there. The
/// PowerVR and the V3D store them in RGBA32UI/I, the Mali refuses them. The native class
/// holds the first 4 / 8 bytes of the RGBA32 texel of the same source.
#[test]
fn the_r32_and_rg32_integer_classes_are_in_the_gc_mask_only() {
    use yakogl::gl::consts::*;
    use yakogl::gl::es3_formats::{convert_row, find, storage_bytes};
    let rows = [
        (GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, GLES_TEXFMT_R32UI, GLES_TEXFMT_RGBA32UI, 4),
        (GL_R32I, GL_RED_INTEGER, GL_INT, GLES_TEXFMT_R32I, GLES_TEXFMT_RGBA32I, 4),
        (GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, GLES_TEXFMT_RG32UI, GLES_TEXFMT_RGBA32UI, 8),
        (GL_RG32I, GL_RG_INTEGER, GL_INT, GLES_TEXFMT_RG32I, GLES_TEXFMT_RGBA32I, 8),
    ];
    for (name, base, type_, native, wide, bytes) in rows {
        let e = find(name).expect("an ES 3.0 format").1;
        assert_eq!(e.storage, [native, wide], "{}: the native class, then the RGBA32 fallback", e.name);
        assert_eq!(gles_texfmt_bytes(native), bytes, "{}", e.name);
        assert_eq!(storage_bytes(native), bytes as usize, "{}", e.name);
        for mask in [PVR_SAMPLED_TEXFMTS, V3D_SAMPLED_TEXFMTS] {
            assert_eq!(mask & gles_texfmt_bit(native), 0, "{}: no other mask has class {native}", e.name);
        }
        assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(native), 0, "{}: GC7000UL has class {native}", e.name);
        assert_eq!(e.storage_in(GC_SAMPLED_TEXFMTS), Some(native), "{}: GC7000UL, its own class", e.name);
        assert_eq!(
            e.storage_in(GC_SAMPLED_TEXFMTS & !gles_texfmt_bit(native)),
            Some(wide),
            "{}: without its own class, the RGBA32 class (two planes, gc-wide128-flip)",
            e.name
        );
        assert_eq!(e.storage_in(PVR_SAMPLED_TEXFMTS), Some(wide), "{}: PowerVR", e.name);
        assert_eq!(e.storage_in(V3D_SAMPLED_TEXFMTS), Some(wide), "{}: V3D", e.name);
        assert_eq!(e.storage_in(0), None, "{}: Mali (mask 0)", e.name);
        assert_eq!(e.storage_in(gles_texfmt_bit(native) | gles_texfmt_bit(wide)), Some(native), "{}", e.name);

        let src: Vec<u8> =
            [0x8000_0001u32, 0xffff_fffbu32][..e.comps as usize].iter().flat_map(|w| w.to_ne_bytes()).collect();
        let mut packed = vec![0xaau8; bytes as usize];
        let mut rgba = vec![0xaau8; 16];
        assert!(convert_row(e, native, &src, base, type_, 1, &mut packed), "{}", e.name);
        assert!(convert_row(e, wide, &src, base, type_, 1, &mut rgba), "{}", e.name);
        assert_eq!(packed[..], src[..], "{}: the source words", e.name);
        assert_eq!(packed[..], rgba[..bytes as usize], "{}: a prefix of the RGBA32 texel", e.name);
    }
}

/// The GL core's narrow classes (30-39) are in the GC7000UL's mask since
/// gc-narrow-flip and in no other back end's: the PowerVR and the V3D keep
/// the RGBA class the ten formats were stored in, the Mali refuses. The native class holds the leading bytes of the
/// RGBA texel of the same source, and `tf_capture` reads both alike.
#[test]
fn the_narrow_classes_are_in_the_gc_mask_only() {
    use yakogl::gl::consts::*;
    use yakogl::gl::es3_formats::{convert_row, find, storage_bytes};
    let rows = [
        (GL_R8_SNORM, GL_RED, GL_BYTE, GLES_TEXFMT_R8_SNORM, GLES_TEXFMT_RGBA8_SNORM, 1, &[0x81u8, 0, 0, 0][..]),
        (GL_RG8_SNORM, GL_RG, GL_BYTE, GLES_TEXFMT_RG8_SNORM, GLES_TEXFMT_RGBA8_SNORM, 2, &[0x7f, 0x81, 0, 0][..]),
        (GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, GLES_TEXFMT_R8UI, GLES_TEXFMT_RGBA8UI, 1, &[0xfb][..]),
        (GL_R8I, GL_RED_INTEGER, GL_BYTE, GLES_TEXFMT_R8I, GLES_TEXFMT_RGBA8I, 1, &[0xfb][..]),
        (GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, GLES_TEXFMT_RG8UI, GLES_TEXFMT_RGBA8UI, 2, &[0xfb, 7][..]),
        (GL_RG8I, GL_RG_INTEGER, GL_BYTE, GLES_TEXFMT_RG8I, GLES_TEXFMT_RGBA8I, 2, &[0xfb, 7][..]),
        (GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, GLES_TEXFMT_R16UI, GLES_TEXFMT_RGBA16UI, 2, &[0xef, 0xbe][..]),
        (GL_R16I, GL_RED_INTEGER, GL_SHORT, GLES_TEXFMT_R16I, GLES_TEXFMT_RGBA16I, 2, &[0xfb, 0xff][..]),
        (GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, GLES_TEXFMT_RG16UI, GLES_TEXFMT_RGBA16UI, 4, &[1, 2, 3, 4][..]),
        (GL_RG16I, GL_RG_INTEGER, GL_SHORT, GLES_TEXFMT_RG16I, GLES_TEXFMT_RGBA16I, 4, &[0xfb, 0xff, 7, 0][..]),
    ];
    for (name, base, type_, native, wide, bytes, src) in rows {
        let e = find(name).expect("an ES 3.0 format").1;
        assert_eq!(e.storage[0], native, "{}: the native class first", e.name);
        assert_eq!(*e.storage.get(1).unwrap(), wide, "{}: then today's RGBA class", e.name);
        assert_eq!(gles_texfmt_bytes(native), bytes, "{}", e.name);
        assert_eq!(storage_bytes(native), bytes as usize, "{}", e.name);
        assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(native), 0, "{}: the GC mask has class {native}", e.name);
        assert_eq!(e.storage_in(GC_SAMPLED_TEXFMTS), Some(native), "{}: stored natively", e.name);
        for mask in [PVR_SAMPLED_TEXFMTS, V3D_SAMPLED_TEXFMTS] {
            assert_eq!(mask & gles_texfmt_bit(native), 0, "{}: no mask has class {native}", e.name);
            assert_eq!(e.storage_in(mask), Some(wide), "{}: the RGBA class, as before", e.name);
        }
        assert_eq!(e.storage_in(0), None, "{}: Mali (mask 0)", e.name);
        assert_eq!(e.storage_in(gles_texfmt_bit(native) | gles_texfmt_bit(wide)), Some(native), "{}", e.name);

        let mut packed = vec![0xaau8; bytes as usize];
        let mut rgba = vec![0xaau8; 8];
        assert!(convert_row(e, native, src, base, type_, 1, &mut packed), "{}", e.name);
        assert!(convert_row(e, wide, src, base, type_, 1, &mut rgba), "{}", e.name);
        assert_eq!(packed[..], rgba[..bytes as usize], "{}: a prefix of the RGBA texel", e.name);
    }
}

/// The constants regs.rs adds for this item are the header's.
#[test]
fn the_new_register_constants_are_the_rnndb_values() {
    for (v, name) in [
        (GC_TEX_FORMAT_E5B9G9R9, "TEXTURE_FORMAT_E5B9G9R9"),
        (GC_TEX_FORMAT_EXT_A2B10G10R10, "TEXTURE_FORMAT_EXT_A2B10G10R10"),
        (GC_TEX_FORMAT_EXT_A8B8G8R8_SNORM, "TEXTURE_FORMAT_EXT_A8B8G8R8_SNORM"),
        (GC_TEX_FORMAT_EXT_A8B8G8R8I, "TEXTURE_FORMAT_EXT_A8B8G8R8I"),
        (GC_TEX_FORMAT_EXT_A16B16G16R16I, "TEXTURE_FORMAT_EXT_A16B16G16R16I"),
        (GC_TEX_FORMAT_EXT_B10G11R11F, "TEXTURE_FORMAT_EXT_B10G11R11F"),
        (GC_TEX_FORMAT_EXT_A2B10G10R10UI, "TEXTURE_FORMAT_EXT_A2B10G10R10UI"),
        (GC_TEXDESC_CONFIG2_SIGNED_INT8, "TE_SAMPLER_CONFIG2_SIGNED_INT8"),
        (GC_TEXDESC_CONFIG2_SIGNED_INT16, "TE_SAMPLER_CONFIG2_SIGNED_INT16"),
    ] {
        assert_eq!(v, rnndb(name), "{name}");
    }
}

/// What the binding adds to the same words, for an old and a new class
/// alike: no alpha reads 1, a depth texture's G and B read R, a PE-order
/// RGBA8 texture is A8R8G8B8 (and only RGBA8 is), a 2D array is a 3D type
/// with the array bit.
#[test]
fn the_binding_bits_apply_to_every_class() {
    for (name, id) in CLASSES {
        if !gc_texfmt(id).decoded {
            continue;
        }
        let base = format_words(&bind(id), false);
        let rgb = format_words(&GlesTextureBind { no_alpha: 1, ..bind(id) }, false);
        assert_eq!(&swizzle_letters(rgb[1])[3..], "1", "{name}: no alpha reads 1");
        let lum = format_words(&GlesTextureBind { depth_luminance: 1, ..bind(id) }, false);
        assert_eq!(&swizzle_letters(lum[1])[1..3], "RR", "{name}: luminance");
        let arr = format_words(&GlesTextureBind { type_: GLES_TEXTYPE_2D_ARRAY, layers: 3, ..bind(id) }, false);
        assert_eq!(arr[0] & 7, GC_TEX_TYPE_3D, "{name}: an array is a volume");
        assert_ne!(arr[1] & GC_TEXDESC_TEXTURE_ARRAY, 0, "{name}: with the array bit");
        let bgra = format_words(&GlesTextureBind { bgra: 1, ..bind(id) }, false);
        if id == GLES_TEXFMT_RGBA8 {
            assert_eq!((bgra[0] >> 13) & 0x1f, GC_TEX_FORMAT_A8R8G8B8, "PE-order RGBA8");
        } else if id != GLES_TEXFMT_SRGB8_A8 {
            assert_eq!(bgra, base, "{name}: bgra is about RGBA8 bytes only");
        }
    }
}

/* ---- 128-bit classes: two G32R32 planes ------------------------------------- */

/// The back-end half of gc-formats.md section 3
/// (docs/notes/gc-128bit-texture-sampling.md): each 128-bit class has a
/// G32R32 plane format, the header's TEXTURE_FORMAT_EXT_G32R32F for RGBA32F
/// and TEXTURE_FORMAT_EXT_G32R32I for both integer classes (Mesa
/// etnaviv_format.c:229-233), and the descriptor words of either plane are
/// those: no CONFIG0 format, the extended one in CONFIG1, TILED, the
/// binding's swizzle, no sign bit and no INT_FILTER. The class itself stays
/// undecoded (no single descriptor reads it) and is in GC_SAMPLED_TEXFMTS
/// since gc-wide128-flip (its doc row names the plane format).
#[test]
fn a_128_bit_class_is_a_pair_of_g32r32_plane_descriptors_in_the_mask() {
    assert_eq!(GC_TEX_FORMAT_EXT_G32R32F, rnndb("TEXTURE_FORMAT_EXT_G32R32F"));
    assert_eq!(GC_TEX_FORMAT_EXT_G32R32I, rnndb("TEXTURE_FORMAT_EXT_G32R32I"));
    for (name, id) in CLASSES {
        let wide = matches!(id, GLES_TEXFMT_RGBA32F | GLES_TEXFMT_RGBA32UI | GLES_TEXFMT_RGBA32I);
        assert_eq!(is_wide128(id), wide, "{name}");
        assert_eq!(wide128_plane_format(id).is_some(), wide, "{name}: a plane format for 128-bit classes only");
        if !wide {
            continue;
        }
        assert!(!gc_texfmt(id).decoded, "{name}: the class itself is still not decoded");
        assert_ne!(GC_SAMPLED_TEXFMTS & gles_texfmt_bit(id), 0, "{name}: sampled, as two planes");
        let plane = wide128_plane_format(id).unwrap();
        let want =
            rnndb(if id == GLES_TEXFMT_RGBA32F { "TEXTURE_FORMAT_EXT_G32R32F" } else { "TEXTURE_FORMAT_EXT_G32R32I" });
        assert_eq!((plane.format, plane.format_ext, plane.config2, plane.int_filter), (0, want, 0, false), "{name}");
        let [c0, c1, c2] = format_words(&bind(id), true);
        assert_eq!((c0 >> 13) & 0x1f, 0, "{name}: no CONFIG0 format");
        assert_eq!(c1 & 0x3f, want, "{name}: CONFIG1 FORMAT_EXT");
        assert_eq!((c0 >> 20) & 3, GC_TEX_ADDRESSING_TILED, "{name}: the planes are tiled");
        assert_eq!(swizzle_letters(c1), "RGBA", "{name}: the binding's swizzle, in both planes");
        assert_eq!(c2, GC_TEXDESC_CONFIG2_BASE, "{name}: no sign bit for 32-bit channels");
    }
}

/// The companion-slot policy: Mesa's unified packing on this core
/// (etnaviv_texture.c:301-322), the stage's k-th 128-bit binding in unit
/// order at `base + count + k`, after every slot the stage's own units take,
/// so no GL unit is ever displaced; nothing past the 32-slot array the two
/// stages share (the binding then samples the black texel, by name).
#[test]
fn a_companion_follows_its_stages_own_slots_and_never_leaves_the_array() {
    use yakogl::vivante::texture::{companion_slot, GC_HW_SAMPLER_SLOTS};
    assert_eq!(GC_HW_SAMPLER_SLOTS, 32);
    assert_eq!(companion_slot(0, 1, 0), Some(1), "one fragment unit: its companion is slot 1");
    assert_eq!(companion_slot(0, 3, 1), Some(4), "the second 128-bit unit of three");
    assert_eq!(companion_slot(5, 2, 0), Some(7), "a vertex stage at 5 with two units");
    assert_eq!(companion_slot(0, 16, 15), Some(31), "sixteen fragment units, all 128-bit, fill the array");
    assert_eq!(companion_slot(16, 16, 0), None, "past slot 31");
}

/// Bytes a texel takes in one plane of the owned storage of class `format`.
fn plane_bpp(format: u8) -> u32 {
    use yakogl::vivante::owned::layout_of;
    layout_of(GLES_TEXTYPE_2D, format, 8, 4, 1, 1).expect("an owned layout").plane_bpp()
}

/// Plane 1 of a level starts half-way into it, after plane 0's layers of
/// `align4(w) * align4(h) * 8` bytes (Mesa etnaviv_resource.h:91-94).
#[test]
fn the_second_plane_starts_half_way_into_each_level() {
    use yakogl::vivante::tex_geom::{second_plane_offset, tiled_layout};
    let t = GlesTextureBind { width: 13, height: 6, layers: 4, mip_levels: 4, ..bind(GLES_TEXFMT_RGBA32UI) };
    let (off, total) = tiled_layout(13, 6, 4, 4, 16);
    let planes = [16 * 8 * 8 * 4, 8 * 4 * 8 * 4, 4 * 4 * 8 * 4, 4 * 4 * 8 * 4];
    for (l, p) in planes.iter().enumerate() {
        assert_eq!(second_plane_offset(&t, l as u32), *p, "level {l}");
        let end = if l < 3 { off[l + 1] } else { total };
        assert_eq!(end - off[l], 2 * p, "level {l}: the two planes");
    }
    assert_eq!(plane_bpp(GLES_TEXFMT_RGBA32UI), 8);
    assert_eq!(plane_bpp(GLES_TEXFMT_RGBA16F), 8);
    assert_eq!(plane_bpp(GLES_TEXFMT_RGBA8), 4);
}

/* ---- the compiler's half: integer look-ups ---------------------------------- */

#[cfg(feature = "shaderc-online")]
mod compiler {
    use std::sync::Mutex;
    use yakogl::shaderc::online::backend::{forget_compiled, SHC_ONLINE};
    use yakogl::shaderc::online::vivante::{decode, listing};
    use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

    /// Held across the compile AND the read of its code: `forget_compiled`
    /// resets the arena the code lives in (tools/source_rules.py, the
    /// rule `compiler-reset`), so the listing is taken before the guard drops.
    static COMPILING: Mutex<()> = Mutex::new(());

    /// The listing of `src`, one line an instruction, or the refusal's log.
    fn compile(stage: u32, src: &str) -> Result<Vec<String>, String> {
        let _serial = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
        forget_compiled();
        let text = std::ffi::CString::new(src).unwrap();
        let mut sh = ShcShader::ZERO;
        let mut log = [0 as core::ffi::c_char; 512];
        let compile = SHC_ONLINE.compile.expect("the online back end compiles");
        // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
        let rc = unsafe { compile(stage, text.as_ptr(), &mut sh, log.as_mut_ptr(), log.len()) };
        let log: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
        if rc != 0 {
            return Err(log);
        }
        // SAFETY: the record's code, `usc_dw` dwords, alive until the next compile.
        let words = unsafe { core::slice::from_raw_parts(sh.usc, sh.usc_dw as usize) };
        Ok(words
            .chunks(4)
            .enumerate()
            .map(|(i, c)| {
                let ins = decode::decode_instr(&c.try_into().unwrap()).expect("decodes");
                let mut t = String::new();
                listing::instr_text(&mut t, i, &ins).unwrap();
                t.split_whitespace().skip(5).collect::<Vec<_>>().join(" ")
            })
            .collect())
    }

    fn ops(listing: &[String]) -> Vec<&str> {
        listing.iter().map(|l| l.split_whitespace().next().unwrap_or("")).collect()
    }

    fn fs(decl: &str, out: &str, body: &str) -> String {
        format!("#version 300 es\nprecision highp float;\n{decl}\nlayout(location = 0) out highp {out} o;\nvoid main() {{ {body} }}\n")
    }

    /// `usampler2D` into a `uvec4` output: the look-up and nothing else,
    /// the float `texld` of the same shape (no conversion either way).
    #[test]
    fn an_integer_lookup_is_the_float_texld_unconverted() {
        let float =
            compile(SHC_STAGE_FRAGMENT, &fs("uniform sampler2D s;\nin vec2 uv;", "vec4", "o = texture(s, uv);"))
                .expect("compiles");
        for (sampler, out) in [("usampler2D", "uvec4"), ("isampler2D", "ivec4")] {
            let src = fs(&format!("uniform highp {sampler} s;\nin vec2 uv;"), out, "o = texture(s, uv);");
            let got = compile(SHC_STAGE_FRAGMENT, &src).unwrap_or_else(|e| panic!("{sampler}: {e}"));
            assert_eq!(got, float, "{sampler}: the same instruction as sampler2D");
        }
    }

    /// The integers are what the shader computes with: integer arithmetic
    /// on the result, and one conversion where the shader asks for a float.
    #[test]
    fn the_result_is_read_as_integers() {
        let add = compile(
            SHC_STAGE_FRAGMENT,
            &fs("uniform highp isampler2D s;\nin vec2 uv;", "ivec4", "o = texture(s, uv) + 1;"),
        )
        .unwrap();
        assert_eq!(ops(&add), ["texld", "add.s32"], "{add:?}");
        let conv = compile(
            SHC_STAGE_FRAGMENT,
            &fs("uniform highp usampler2D s;\nin vec2 uv;", "vec4", "o = vec4(texture(s, uv));"),
        )
        .unwrap();
        assert_eq!(ops(&conv), ["texld", "i2f.u32"], "{conv:?}");
    }

    /// The other shapes: textureLod on a 3D texture (texldl), a 2D array
    /// and a cube (texld), texelFetch (txf with Mesa's 0x1100,
    /// etnaviv_compiler_nir_emit.c:234-236), textureProj, in both stages.
    #[test]
    fn every_float_shape_selects_for_integer_samplers() {
        let cases = [
            ("uniform highp usampler3D s;\nin vec3 c;", "uvec4", "o = textureLod(s, c, 1.0);", "texldl"),
            ("uniform highp isampler2DArray s;\nin vec3 c;", "ivec4", "o = texture(s, c);", "texld"),
            ("uniform highp usamplerCube s;\nin vec3 c;", "uvec4", "o = texture(s, c);", "texld"),
            ("uniform highp isampler2D s;\nin vec3 c;", "ivec4", "o = textureProj(s, c);", "texld"),
            ("uniform highp isampler2D s;", "ivec4", "o = texelFetch(s, ivec2(1, 2), 0);", "txf"),
            ("uniform highp usampler2D s;\nin vec2 c;", "uvec4", "o = texture(s, c, 1.0);", "texldb"),
        ];
        for (decl, out, body, op) in cases {
            let got = compile(SHC_STAGE_FRAGMENT, &fs(decl, out, body)).unwrap_or_else(|e| panic!("{body}: {e}"));
            assert!(ops(&got).contains(&op), "{body}: {op} in {got:?}");
            assert!(!ops(&got).iter().any(|o| o.starts_with("i2f") || o.starts_with("f2i")), "{body}: {got:?}");
            if op == "txf" {
                assert!(got.iter().any(|l| l.contains("4352")), "txf's 0x1100: {got:?}");
            }
        }
        let vs = "#version 300 es\nuniform highp usampler2D s;\nin vec4 p;\nflat out highp uvec4 v;\n\
                  void main() { v = textureLod(s, p.xy, 0.0); gl_Position = p; }\n";
        let got = compile(SHC_STAGE_VERTEX, vs).expect("a vertex-stage integer look-up compiles");
        assert!(ops(&got).contains(&"texldl"), "{got:?}");
    }

    /// An offset look-up on an integer sampler is the float one too: the
    /// coordinate moved (select/tex_offset.rs), then one `texld`.
    #[test]
    fn an_offset_lookup_selects_as_the_float_one() {
        let got = compile(
            SHC_STAGE_FRAGMENT,
            &fs("uniform highp isampler2D s;\nin vec2 uv;", "ivec4", "o = textureOffset(s, uv, ivec2(1, 0));"),
        )
        .unwrap_or_else(|e| panic!("textureOffset on an isampler2D: {e}"));
        assert_eq!(ops(&got).iter().filter(|o| o.starts_with("tex")).count(), 1, "{got:?}");
        assert!(ops(&got).contains(&"texld"), "{got:?}");
    }
}
