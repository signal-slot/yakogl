// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! cube map completeness, face by face: dEQP-GLES2 texture.completeness.cube.*.

use super::*;

/// dEQP's face order (s_cubeTargets): -X, +X, -Y, +Y, -Z, +Z.
const DEQP_FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
];

/// An 8x8 cube map's whole chain, as dEQP's IncompleteCube*Case builds
/// one: level by level, the six faces in dEQP's order; `spec(face,
/// level)` gives each image's side and format. The error of each call is
/// not looked at (with GL_OES_texture_npot listed, a NPOT level above 0
/// is GL_NO_ERROR, which is what dEQP expects). True when complete.
fn cube_chain_is_complete(gl: &TestGl, spec: impl Fn(usize, i32) -> (GLsizei, GLenum)) -> bool {
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(64, 9);
    for level in 0..4 {
        for (f, &target) in DEQP_FACES.iter().enumerate() {
            let (side, format) = spec(f, level);
            // SAFETY: `px` holds 8x8 texels of 4 bytes, more than any image here reads.
            unsafe { glTexImage2D(target, level, format as GLint, side, side, 0, format, GL_UNSIGNED_BYTE, ptr(&px)) };
            gl.error();
        }
    }
    draw::texture_bind_2d(&gl.ctx().objs_ref().textures[cube as usize]).incomplete == 0
}

#[test]
fn a_whole_cube_chain_is_complete() {
    let gl = TestGl::new(8, 8);
    assert!(cube_chain_is_complete(&gl, |_, l| (8 >> l, GL_RGBA)));
}

/// dEQP random_teximage2d.2d_5 and 2d_7 (AM62P): a non-square chain's
/// first upload is a level whose short side is already 1, which reads
/// as a square chain; the next level shows the real shape, and the
/// chain is laid out again keeping the level that fits it. The orders
/// are the qpa's: 32x4 levels 5, 2, 4, 3, 1, 0 and 256x64 levels 8, 5,
/// 2, 7, 0, 6, 1, 4, 3.
#[test]
fn a_non_square_chain_whose_first_level_has_a_side_of_1_is_complete() {
    for (w, h, order) in [(32, 4, &[5, 2, 4, 3, 1, 0][..]), (256, 64, &[8, 5, 2, 7, 0, 6, 1, 4, 3][..])] {
        let gl = TestGl::new(8, 8);
        let name = new_tex();
        for &level in order {
            let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
            tex_image(level, lw, lh, GL_RGBA, GL_UNSIGNED_BYTE, &solid((lw * lh) as usize, level as u8 + 1));
            assert_eq!(gl.error(), GL_NO_ERROR, "{w}x{h} level {level}");
        }
        let t = &gl.ctx().objs_ref().textures[name as usize];
        let levels = order.len() as u32;
        assert_eq!((t.width, t.height), (w as u32, h as u32));
        assert_eq!((t.level_defined, t.level_bad), (((1u32 << levels) - 1) as u16, 0), "{w}x{h}");
        assert_eq!(draw::texture_bind_2d(t).incomplete, 0, "{w}x{h}: complete");
        let s = storage(&gl, name);
        for l in 0..levels {
            let o = t.level_off[l as usize] as usize;
            assert_eq!(s[o..o + 4], [l as u8 + 1; 4], "{w}x{h}: level {l}'s texels");
        }
    }
}

/// dEQP-GLES2/3 texture.specification.random_teximage2d uploads a 2D
/// chain's levels in random order: levels uploaded before level 0 are
/// kept (the chain is laid out from the first of them), and a level 0 of
/// the same size and format keeps the levels already there. Both were
/// lost until 2026-09-24 (AM62P: every failing case uploaded a level
/// above 0 first). A level 0 of another size still lays the chain out
/// again.
#[test]
fn a_2d_chain_uploaded_out_of_order_is_complete() {
    let gl = TestGl::new(8, 8);
    let name = new_tex();
    for (level, side, v) in [(2, 2, 3u8), (1, 4, 2), (0, 8, 1), (3, 1, 4)] {
        tex_image(level, side, side, GL_RGBA, GL_UNSIGNED_BYTE, &solid((side * side) as usize, v));
        assert_eq!(gl.error(), GL_NO_ERROR, "level {level}");
    }
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.level_defined, t.level_bad, t.levels), (8, 0xf, 0, 4));
    assert_eq!(draw::texture_bind_2d(t).incomplete, 0, "every level present, mipmap filter");
    let s = storage(&gl, name);
    for (level, v) in [(1usize, 2u8), (2, 3), (3, 4)] {
        let o = t.level_off[level] as usize;
        assert_eq!(s[o..o + 4], [v; 4], "level {level}'s texels kept");
    }
    /* level 0 again at the same size keeps the chain */
    tex_image(0, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, &solid(64, 5));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.level_defined, draw::texture_bind_2d(t).incomplete), (0xf, 0));
    /* at another size it starts a new chain: incomplete until filled */
    tex_image(0, 4, 4, GL_RGBA, GL_UNSIGNED_BYTE, &solid(16, 6));
    let t = &gl.ctx().objs_ref().textures[name as usize];
    assert_eq!((t.width, t.level_defined, draw::texture_bind_2d(t).incomplete), (4, 1, 1));
}

/// dEQP random_teximage2d.cube_*: a cube's first upload is a level above
/// 0 of some face, then the rest in random order. The first lays out the
/// cube's chain (level 0 unspecified until it comes); every level of every
/// face is kept. They were lost until 2026-09-24 (AM62P cube_1/2/8).
#[test]
fn a_cube_uploaded_in_random_order_is_complete() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(64, 9);
    /* face 2 levels 2, 1, 0 first, then every other (face, level) in a scrambled order */
    let mut order: Vec<(usize, i32)> = std::vec![(2, 2), (2, 1), (2, 0)];
    for k in 0..24usize {
        let (f, l) = ((k * 5) % 6, ((k * 7) % 4) as i32);
        if f != 2 && !order.contains(&(f, l)) {
            order.push((f, l));
        }
    }
    for f in 0..6 {
        for l in 0..4 {
            if !order.contains(&(f, l)) {
                order.push((f, l));
            }
        }
    }
    assert_eq!(order.len(), 24);
    for (f, level) in order {
        let side = 8 >> level;
        // SAFETY: `px` holds 8x8 RGBA texels, more than any level reads.
        unsafe {
            glTexImage2D(DEQP_FACES[f], level, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
        };
        assert_eq!(gl.error(), GL_NO_ERROR, "face {f} level {level}");
    }
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.faces_set, t.level_faces[1], t.level_faces[2], t.level_faces[3]), (0x3f, 0x3f, 0x3f, 0x3f));
    assert_eq!(draw::texture_bind_2d(t).incomplete, 0);
}

/// dEQP's glu::TextureCube uploads face by face, each face's whole chain
/// (-X first), so +X's level 0 arrives after -X's levels 1..: it must
/// not throw them away. The storage was laid out again for every +X
/// level 0 and -X's per-face record (level_faces, aae1c448) went with
/// it; AM62P texture.filtering.cube.*_mipmap_* (36) read incomplete.
/// Before aae1c448 the per-level record was put back by the later
/// faces, which hid it.
#[test]
fn a_cube_uploaded_face_by_face_whole_chains_is_complete() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(64, 9);
    for &target in DEQP_FACES.iter() {
        for level in 0..4 {
            let side = 8 >> level;
            // SAFETY: `px` holds 8x8 RGBA texels, more than any level reads.
            unsafe {
                glTexImage2D(target, level, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
            };
        }
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
    let t = &gl.ctx().objs_ref().textures[cube as usize];
    assert_eq!((t.faces_set, t.level_faces[1], t.level_faces[3]), (0x3f, 0x3f, 0x3f));
    assert_eq!(draw::texture_bind_2d(t).incomplete, 0);
    /* the -X face's level 1 texels are still there (not a cleared re-layout) */
    let (lw, pitch) = (4u32, t.level_pitch(4) as usize);
    let off = t.level_off[1] as usize + lw as usize * pitch * 4; /* -X is face 1: one face of lw rows in */
    assert_eq!(storage(&gl, cube)[off..off + 4], [9u8; 4]);
}

/// Level 0 of all six faces, then glGenerateMipmap: complete.
#[test]
fn a_cube_with_generated_mipmaps_is_complete() {
    let gl = TestGl::new(8, 8);
    let cube = bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(64, 9);
    for &target in DEQP_FACES.iter() {
        // SAFETY: `px` holds the 8x8 RGBA image.
        unsafe { glTexImage2D(target, 0, GL_RGBA as GLint, 8, 8, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px)) };
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_NO_ERROR);
    assert_eq!(draw::texture_bind_2d(&gl.ctx().objs_ref().textures[cube as usize]).incomplete, 0);
}

/// npot_size_level_0_pos_x: +X's level 0 is 7x7 among 8x8 faces. It
/// is the first face to lay the storage out again, and when the
/// allocation was reused the record of it survived the next face's
/// layout: the cube read complete.
#[test]
fn a_cube_face_of_another_size_at_level_0_leaves_it_incomplete() {
    let gl = TestGl::new(8, 8);
    let spec = |f, l| (if f == 1 && l == 0 { 7 } else { 8 >> l }, GL_RGBA);
    assert!(!cube_chain_is_complete(&gl, spec));
}

/// format_mismatch_rgba_rgb_level_0_neg_z: an RGB -Z level 0 among
/// RGBA faces. RGB and RGBA share the stored texel format, so the face
/// was no difference to the layout and the last face's RGBA hid it.
#[test]
fn a_cube_face_of_another_format_at_level_0_leaves_it_incomplete() {
    let gl = TestGl::new(8, 8);
    let spec = |f, l| (8 >> l, if f == 4 && l == 0 { GL_RGB } else { GL_RGBA });
    assert!(!cube_chain_is_complete(&gl, spec));
}

/// npot_size_level_1_neg_x: -X's level 1 is 3x3 where the chain has
/// 4x4. Refused (ES 2.0 reporting) or recorded as not fitting, the
/// other five faces' level 1 must not make the level whole: the record
/// is per face (`level_faces`).
#[test]
fn a_cube_face_missing_or_misfit_at_level_1_leaves_it_incomplete() {
    let gl = TestGl::new(8, 8);
    let spec = |f, l| (if f == 0 && l == 1 { 3 } else { 8 >> l }, GL_RGBA);
    assert!(!cube_chain_is_complete(&gl, spec));
    /* the face given its right image makes it whole again */
    let px = solid(16, 9);
    // SAFETY: `px` holds the 4x4 image.
    unsafe {
        glTexImage2D(GL_TEXTURE_CUBE_MAP_NEGATIVE_X, 1, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px))
    };
    assert_eq!(gl.error(), GL_NO_ERROR);
    let cube = gl.ctx().bound_texture_cube[0];
    assert_eq!(draw::texture_bind_2d(&gl.ctx().objs_ref().textures[cube as usize]).incomplete, 0);
}

/// `generatemipmap_incomplete_cube`: a cube map needs all six faces at one
/// size. A face respecified at another size lays the storage out again,
/// which is what clears the record.
#[test]
fn generate_mipmap_needs_every_cube_face() {
    let gl = TestGl::new(8, 8);
    bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(16, 7);
    for f in 0..5u32 {
        // SAFETY: `px` holds the 2x2 RGBA image.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                2,
                2,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr(&px),
            )
        };
        assert_eq!(gl.error(), GL_NO_ERROR, "face {f}");
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "five faces of six");

    /* the sixth face completes it */
    // SAFETY: `px` holds the 2x2 RGBA image.
    unsafe {
        glTexImage2D(GL_TEXTURE_CUBE_MAP_NEGATIVE_Z, 0, GL_RGBA as GLint, 2, 2, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
    }
    assert_eq!(gl.error(), GL_NO_ERROR, "six faces at one size");
}

/// Immutable storage defines all six faces at once, so a cube map laid out
/// by glTexStorage2D is complete before any texel is uploaded.
#[test]
fn generate_mipmap_accepts_an_immutable_cube_map() {
    let gl = TestGl::new(8, 8);
    bind_new(GL_TEXTURE_CUBE_MAP);
    // SAFETY: plain GL calls.
    unsafe {
        glTexStorage2D(GL_TEXTURE_CUBE_MAP, 2, GL_RGBA8, 2, 2);
        assert_eq!(gl.error(), GL_NO_ERROR);
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
    }
    assert_eq!(gl.error(), GL_NO_ERROR);
}

/// `generatemipmap_npot_wdt_hgt`: ES 2.0 without GL_OES_texture_npot has
/// no mip chain for a non-power-of-two image, so asking for one is an
/// error (NPOT_RESTRICTED). ES 3.0 dropped the rule, and the ES 2.0
/// surface claims GL_OES_texture_npot, which drops it too (what dEQP's
/// case is predicted to do then: docs/es2-cts-failures.md).
#[test]
fn generate_mipmap_of_a_npot_texture_follows_the_reported_version() {
    let gl = TestGl::new(8, 8);
    new_tex();
    for (w, h) in [(4, 5), (5, 4), (5, 5)] {
        tex_image(0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, &[]);
        assert_eq!(gl.error(), GL_NO_ERROR, "{w}x{h}");
        // SAFETY: plain GL call.
        unsafe { glGenerateMipmap(GL_TEXTURE_2D) };
        let want = if NPOT_RESTRICTED { GL_INVALID_OPERATION } else { GL_NO_ERROR };
        assert_eq!(gl.error(), want, "{w}x{h}");
    }
}

/// Re-uploading one face of a complete cube map at the same size leaves
/// it complete. The storage is kept when the size and format match, so
/// the other five faces' texels are still there and their record must
/// stand -- an application refreshing one face of a dynamic environment
/// map every frame is doing nothing wrong.
#[test]
fn respecifying_one_face_of_a_cube_map_keeps_the_others() {
    let gl = TestGl::new(8, 8);
    bind_new(GL_TEXTURE_CUBE_MAP);
    let px = solid(4, 3);
    let face_image = |f: u32, v: u8| {
        let px = solid(4, v);
        // SAFETY: `px` holds the 2x2 RGBA face image.
        unsafe {
            glTexImage2D(
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + f,
                0,
                GL_RGBA as GLint,
                2,
                2,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                ptr(&px),
            )
        };
    };
    let _ = px;
    for f in 0..6u32 {
        face_image(f, 10 * f as u8);
    }
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_NO_ERROR, "six faces at one size: complete");

    /* face 0 again, same size and format */
    face_image(0, 99);
    assert_eq!(gl.error(), GL_NO_ERROR);
    // SAFETY: plain GL call.
    unsafe { glGenerateMipmap(GL_TEXTURE_CUBE_MAP) };
    assert_eq!(gl.error(), GL_NO_ERROR, "the other five faces are still specified");

    /* and they really are still there: face 5's texels survived */
    let name = gl.ctx().bound_texture_cube[0];
    let t = &gl.ctx().objs_ref().textures[name as usize];
    let (w, h) = (t.width, t.height);
    assert_eq!((w, h), (2, 2));
    let s = storage(&gl, name);
    let pitch = t.level_pitch(w) as usize * 4;
    assert_eq!(s[5 * h as usize * pitch], 50, "face 5 keeps its texels");
    assert_eq!(s[0], 99, "face 0 has the new ones");

    /* a face at a DIFFERENT size does lay the storage out again, and the
     * cube map is incomplete until every face is given the new size */
    // SAFETY: `px` holds the 4x4 RGBA face image.
    unsafe {
        let px = solid(16, 7);
        glTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X, 0, GL_RGBA as GLint, 4, 4, 0, GL_RGBA, GL_UNSIGNED_BYTE, ptr(&px));
        glGenerateMipmap(GL_TEXTURE_CUBE_MAP);
    }
    assert_eq!(gl.error(), GL_INVALID_OPERATION, "one face at 4x4, five at nothing");
}
