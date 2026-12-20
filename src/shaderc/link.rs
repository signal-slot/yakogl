// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The link rule both shader back ends apply.
//!
//! `ShcShader`'s vertex section stores only `vs_output_size`, not the list of
//! output varyings, so the check is: every FS input varying lands inside the
//! VS output vector (`vtxout_off + components <= vs_output_size`, and past
//! `gl_Position`, which occupies dwords 0..3), and a named input takes the
//! offset of the VS output of the same name. Exact per-location component
//! matching against the VS's individual outputs is not expressible with the
//! current header (noted in `SHADERC_NOTES.md`); when that field is added this
//! check can be tightened.
//!
//! It lives here rather than in `offline.rs` because the in-process compiler
//! runs the identical rule on the identical structs: where a shader came from
//! changes nothing about how the two stages are wired together. Only the name
//! the log is prefixed with differs, so the caller passes it.

use core::ffi::c_char;
use core::fmt::Write;

use super::{ShcShader, ShcVarying};
#[cfg(feature = "gpu-vivante")]
use super::{SHC_VIV_MAX_IO, SHC_VIV_NO_REG, SHC_VIV_POINT_COORD};
use crate::util::{Bytes, CStrWriter, EINVAL};

/// `gl_Position` occupies the first four dwords of the VS output vector.
pub const VS_POS_DWORDS: u32 = 4;

/* Every name below is read whole, through `shaderc::varying_name` and
 * `viv_{in,out}_name`: the record's fixed 32-byte field keeps 31 bytes of a
 * name, and the online back end keeps every longer name beside the record
 * (`ShcNames`, issue #29187). Two names that share their first 31 bytes
 * pair as the different names they are; nothing is matched on a cut field. */

/// Pair the FS inputs with the VS outputs and bounds-check them. `who` names
/// the back end in the log (`"offline shaderc"`, `"online shaderc"`).
pub fn by_name(vs: &ShcShader, fs: &mut ShcShader, log: &mut CStrWriter, who: &str) -> i32 {
    let vs_outputs: &[ShcVarying] = &vs.varyings[..(vs.num_varyings as usize).min(vs.varyings.len())];
    let num_inputs = (fs.num_varyings as usize).min(fs.varyings.len());

    /* GLSL ES 1.00 pairs: a fragment input reads the vertex output of the
     * same name, wherever each shader placed it. A matrix varying is listed
     * column by column, the later columns unnamed (pco's record and the
     * online compiler's both), and the vertex shader packs its columns
     * consecutively: an unnamed input follows the one before it. Skipping
     * it left a later column at the fragment shader's own packing, which is
     * the vertex shader's only when nothing precedes the matrix there. */
    let mut prev: Option<(u8, u8)> = None;
    for i in 0..num_inputs {
        let name = super::varying_name(fs, i);
        if name.is_empty() {
            /* A column has one to four components; an empty entry (a
             * count past what the record filled) keeps its own offset for
             * the checks below to refuse. */
            let v = &mut fs.varyings[i];
            if let Some((off, comps)) = prev.filter(|_| (1..=4).contains(&v.components)) {
                v.vtxout_off = off + comps;
                prev = Some((v.vtxout_off, v.components));
            }
            continue;
        }
        let o = (0..vs_outputs.len()).find(|&j| super::varying_name(vs, j) == name).map(|j| &vs_outputs[j]);
        match o {
            Some(o) if o.components >= fs.varyings[i].components => {
                let v = &mut fs.varyings[i];
                v.vtxout_off = o.vtxout_off;
                prev = Some((v.vtxout_off, v.components));
            }
            _ => {
                let _ = write!(
                    log,
                    "{who}: fragment varying '{}{}",
                    Bytes(name),
                    if o.is_some() {
                        "' is narrower in the vertex shader"
                    } else {
                        "' is not written by the vertex shader"
                    }
                );
                return -EINVAL;
            }
        }
    }

    if (vs.vs_output_size as u32) < VS_POS_DWORDS {
        let _ = write!(log, "{who}: VS emits no gl_Position (vs_output_size={})", vs.vs_output_size);
        return -EINVAL;
    }

    for v in fs.varyings[..num_inputs].iter() {
        let end = v.vtxout_off as u32 + v.components as u32;

        if (v.vtxout_off as u32) < VS_POS_DWORDS {
            let _ =
                write!(log, "{who}: FS varying loc{} overlaps gl_Position (vtxout_off={})", v.location, v.vtxout_off);
            return -EINVAL;
        }
        if end > vs.vs_output_size as u32 {
            let _ = write!(
                log,
                "{who}: FS varying loc{} reads VS output dwords up to {} but VS emits only {}",
                v.location, end, vs.vs_output_size
            );
            return -EINVAL;
        }
    }

    0
}

/// What both back ends' `struct shc_backend.link` reduces to: the null
/// checks, then [`by_name`].
///
/// # Safety
/// `vs` and `fs` are null or point at distinct valid `ShcShader` objects;
/// `log` is null or valid for `log_sz` bytes.
pub unsafe fn link_shaders(
    vs: *const ShcShader,
    fs: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
    who: &str,
) -> i32 {
    // SAFETY: the caller passes a null log or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };

    if vs.is_null() || fs.is_null() {
        let _ = write!(log, "{who}: NULL VS/FS in link");
        return -EINVAL;
    }
    // SAFETY: both are non-null and point at distinct shc_shader objects (the
    // program's VS and its private FS copy) that nothing else touches during
    // the call.
    let (vs, fs) = unsafe { (&*vs, &mut *fs) };
    by_name(vs, fs, &mut log, who)
}

/* ---- the V3D 4.2 ---------------------------------------------------------- *
 *
 * The V3D pairs nothing at this level: the program compile (at link, in the
 * online back end) lays the vertex shader's outputs out in the order the
 * fragment shader reads them, by their whole names, and refuses a fragment
 * input no vertex output of that name feeds. What is left for the table
 * rule is the null checks.
 */

/// The V3D's `struct shc_backend.link` table rule: the null checks of
/// [`link_shaders`], without the PowerVR's vertex output offsets (the
/// program compile places the outputs).
///
/// # Safety
/// As [`link_shaders`].
#[cfg(feature = "gpu-v3d")]
pub unsafe fn link_shaders_v3d(
    vs: *const ShcShader,
    fs: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
    who: &str,
) -> i32 {
    // SAFETY: the caller passes a null log or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };
    if vs.is_null() || fs.is_null() {
        let _ = write!(log, "{who}: NULL VS/FS in link");
        return -EINVAL;
    }
    0
}

/* ---- the same question on the Vivante GC7000 --------------------------- *
 *
 * That GPU pairs the stages by register: the fragment shader reads varying i
 * from its input register i+1, and the vertex shader's output map has to name
 * the register that feeds it. Matching is by GLSL name (what `varying` means
 * in GLSL ES 1.00), falling back to the slot when a shader carries none.
 *
 * It lives beside `by_name` for the reason that module doc gives: every back
 * end must apply one rule. A back end that ran the PowerVR check instead on
 * this GPU would fail every link with "VS emits no gl_Position", since
 * `vs_output_size` is unused here and always 0.
 */
#[cfg(feature = "gpu-vivante")]
pub fn by_register(vs: &ShcShader, fs: &mut ShcShader, log: &mut CStrWriter, who: &str) -> i32 {
    let outs = &vs.viv.out[..(vs.viv.num_out as usize).min(SHC_VIV_MAX_IO)];

    /* The registers this GPU has for the varyings the program uses. This
     * is the machine's rule, not the language's: the GC7000 gives every
     * varying a register of its own, so it counts varyings where GLSL ES
     * 1.00 Appendix A 7 packs them (`packing`, applied before this by the
     * back ends that know the varyings' types), and it refuses more than 15
     * floats although they pack into four rows (SHADERC_NOTES.md, "The
     * resource budget"). Counted twice: as rows against MAX_VARYING_VECTORS
     * and as components against the component limits (ES 3.0 2.12.8).
     * Nothing past the link may be the first to see an out-of-range
     * program: the ninth vec4 varying once panicked in the draw (6719382). */
    /* a copy: the loop below writes `vs_reg_of_in` beside it */
    let list = fs.viv.in_;
    let used = &list[..usize::from(fs.viv.num_in).min(SHC_VIV_MAX_IO)];
    /* Rows, as the machine moves them: a packed row of several varyings is
     * one (docs/notes/gc-varying-packing.md). Components count the
     * varyings' own, not a row's padding. */
    let rows = crate::shaderc::viv_rows(used).count();
    let components: usize = used.iter().filter(|i| !i.is_pad()).map(|i| i.components as usize).sum();
    let max_vectors = crate::gl::context::MAX_VARYING_VECTORS;
    if rows > max_vectors || components > max_vectors * 4 {
        let _ = write!(
            log,
            "{who}: {rows} varying rows, {components} components, exceed GL_MAX_VARYING_VECTORS {max_vectors} / GL_MAX_VARYING_COMPONENTS {}",
            max_vectors * 4
        );
        return -EINVAL;
    }

    for row in crate::shaderc::viv_rows(used) {
        /* the vertex output register that feeds the row: every varying of
         * the row must come from it, at the lanes the row gives it */
        let mut row_reg = None;
        for i in row.first..row.end {
            let in_ = used[i];
            if in_.is_pad() {
                continue;
            }
            let in_name = super::viv_in_name(fs, i);
            /* gl_PointCoord's row has no vertex output: the rasteriser makes it
             * (Mesa's etnaviv gives it VS register 0, which the driver does for
             * NO_REG). A `gl_` name is no user varying, so this is only ever that
             * row. It is counted in the limits above, as GLSL ES 1.00 Appendix A
             * 7 counts a referenced gl_PointCoord. */
            if in_name == SHC_VIV_POINT_COORD.as_bytes() {
                continue;
            }
            let out = (0..outs.len()).find(|&j| {
                let out_name = super::viv_out_name(vs, j);
                if !in_name.is_empty() && !out_name.is_empty() {
                    in_name == out_name
                } else {
                    in_.slot == outs[j].slot
                }
            });
            let Some(j) = out.filter(|&j| outs[j].components >= in_.components) else {
                let _ = write!(
                    log,
                    "{who}: fragment varying {i} '{}{}",
                    Bytes(in_name),
                    if out.is_some() {
                        "' is narrower in the vertex shader"
                    } else {
                        "' is not written by the vertex shader"
                    }
                );
                return -EINVAL;
            };
            let (vs_lane, fs_lane) = (crate::shaderc::viv_lane(outs, j), crate::shaderc::viv_lane(used, i));
            if vs_lane != fs_lane || row_reg.is_some_and(|r| r != outs[j].reg) {
                let _ = write!(
                    log,
                    "{who}: fragment varying '{}' is in lane {fs_lane} of its input row, but the vertex shader \
                     writes it in lane {vs_lane} of register {} (the varying rows of the two stages differ)",
                    Bytes(in_name),
                    outs[j].reg
                );
                return -EINVAL;
            }
            row_reg = Some(outs[j].reg);
        }
        for i in row.first..row.end {
            fs.viv.vs_reg_of_in[i] = row_reg.unwrap_or(SHC_VIV_NO_REG);
        }
    }
    0
}

/// `by_register` behind the C signature both back ends register.
///
/// # Safety
/// `vs` and `fs` are null or point at distinct valid `ShcShader` objects;
/// `log` is null or valid for `log_sz` bytes.
#[cfg(feature = "gpu-vivante")]
pub unsafe fn link_shaders_viv(
    vs: *const ShcShader,
    fs: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
    who: &str,
) -> i32 {
    // SAFETY: the caller passes a null log or one valid for log_sz bytes.
    let mut log = unsafe { CStrWriter::new(log, log_sz) };

    if vs.is_null() || fs.is_null() {
        let _ = write!(log, "{who}: NULL VS/FS in link");
        return -EINVAL;
    }
    // SAFETY: both are non-null and point at distinct shc_shader objects.
    let (vs, fs) = unsafe { (&*vs, &mut *fs) };
    by_register(vs, fs, &mut log, who)
}

/// The by-name pairing, on both GPUs' link arms.
///
/// `offline.rs` has the PowerVR pairing tests, but its whole test module is
/// compiled out under `gpu-vivante`, so the GC7000 arm needs its own: the
/// pairing is the same rule on both paths, so that a Qt shader cannot be
/// wired one way on one GPU and another way on the other.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaderc::{ShcAttrib, ShcUniform, SHC_UNIFORM_NO_BLOCK};
    use crate::util::{cstr_bytes, set_name};
    use std::string::String;

    /// A one-varying stage, named.
    #[cfg(not(feature = "gpu-vivante"))]
    fn with_varying(name: &[u8]) -> ShcShader {
        let mut s = ShcShader::ZERO;
        set_name(&mut s.varyings[0].name, name);
        s.varyings[0].components = 2;
        /* Past gl_Position, which owns the first four dwords of the vector. */
        s.varyings[0].vtxout_off = 4;
        s.num_varyings = 1;
        s.vs_output_size = 6;
        s
    }

    fn with_attrib(name: &[u8]) -> ShcShader {
        let mut s = ShcShader::ZERO;
        s.attribs[0] = ShcAttrib::ZERO;
        set_name(&mut s.attribs[0].name, name);
        s.num_attribs = 1;
        s.vs_output_size = 4;
        s
    }

    fn uniform(name: &[u8]) -> ShcUniform {
        let mut u = ShcUniform::ZERO;
        set_name(&mut u.name, name);
        u.dword_off = SHC_UNIFORM_NO_BLOCK;
        u
    }

    /// Run whichever link arm this build has, and return its code and log.
    ///
    /// # Safety
    /// `vs` and `fs` outlive the call, as do any uniform tables they point at.
    unsafe fn run(vs: &ShcShader, fs: &mut ShcShader) -> (i32, String) {
        let mut log = [0x55 as c_char; 256];
        // SAFETY: two distinct valid shaders and a log of the stated size.
        let rc = unsafe {
            #[cfg(feature = "gpu-vivante")]
            {
                link_shaders_viv(vs, fs, log.as_mut_ptr(), log.len(), "test")
            }
            #[cfg(not(feature = "gpu-vivante"))]
            {
                link_shaders(vs, fs, log.as_mut_ptr(), log.len(), "test")
            }
        };
        // SAFETY: the writer NUL-terminated the log.
        let text = unsafe { cstr_bytes(log.as_ptr()) };
        (rc, String::from_utf8(text.to_vec()).unwrap())
    }

    /// A program whose fragment shader reads `n` varyings of `comps`
    /// components, each written by the vertex shader by name.
    #[cfg(feature = "gpu-vivante")]
    fn viv_pair(n: usize, comps: u8) -> (ShcShader, ShcShader) {
        use crate::shaderc::ShcVivIo;
        let (mut vs, mut fs) = (ShcShader::ZERO, ShcShader::ZERO);
        for i in 0..n {
            let mut io = ShcVivIo { reg: 1 + i as u8, slot: 1 + i as u8, components: comps, interp: 0, name: [0; 32] };
            set_name(&mut io.name, format!("v{i}").as_bytes());
            vs.viv.out[i] = io;
            fs.viv.in_[i] = io;
        }
        vs.viv.num_out = n as u8;
        fs.viv.num_in = n as u8;
        (vs, fs)
    }

    /// A program using one varying more than GL_MAX_VARYING_VECTORS reports
    /// fails to link, with a log naming the limit; at the limit it links. By
    /// rows, since this machine gives each varying a register whatever its
    /// width: sixteen floats are refused though they are only 16 components.
    #[cfg(feature = "gpu-vivante")]
    #[test]
    fn a_program_past_the_reported_varying_limits_fails_to_link() {
        let max = crate::gl::context::MAX_VARYING_VECTORS;
        let (vs, mut fs) = viv_pair(max, 4);
        // SAFETY: two valid shaders.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, 0, "{max} vec4 varyings, {} components, are within the limits: {log}", max * 4);
        for comps in [4u8, 1] {
            let (vs, mut fs) = viv_pair(max + 1, comps);
            // SAFETY: two valid shaders.
            let (rc, log) = unsafe { run(&vs, &mut fs) };
            assert_eq!(rc, -EINVAL, "{} varyings of {comps} must not link", max + 1);
            assert!(log.contains("GL_MAX_VARYING_VECTORS"), "the log names the limit: {log}");
        }
    }

    /// gl_PointCoord's fragment input row has no vertex output and links
    /// anyway, unpaired (NO_REG: the driver gives it VS register 0, as Mesa
    /// does), while the varying beside it still pairs; and it counts toward
    /// the limits, as GLSL ES 1.00 Appendix A 7 counts a referenced
    /// gl_PointCoord: the most varyings plus it is one row too many.
    #[cfg(feature = "gpu-vivante")]
    #[test]
    fn gl_point_coord_links_unpaired_and_counts_toward_the_limits() {
        use crate::shaderc::{ShcVivIo, SHC_VIV_POINT_COORD};
        let with_pntc = |n: usize| {
            let (vs, mut fs) = viv_pair(n, 4);
            let mut p = ShcVivIo { reg: 1 + n as u8, slot: 25, components: 2, interp: 0, name: [0; 32] };
            set_name(&mut p.name, SHC_VIV_POINT_COORD.as_bytes());
            fs.viv.in_[n] = p;
            fs.viv.num_in = n as u8 + 1;
            (vs, fs)
        };
        let (vs, mut fs) = with_pntc(1);
        // SAFETY: two valid shaders.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, 0, "a vertex shader need not write gl_PointCoord: {log}");
        assert_eq!(fs.viv.vs_reg_of_in[0], 1, "the varying still pairs");
        assert_eq!(fs.viv.vs_reg_of_in[1], SHC_VIV_NO_REG, "gl_PointCoord is unpaired");

        let max = crate::gl::context::MAX_VARYING_VECTORS;
        let (vs, mut fs) = with_pntc(max);
        // SAFETY: two valid shaders.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, -EINVAL, "{max} varyings and gl_PointCoord are {} rows", max + 1);
        assert!(log.contains("GL_MAX_VARYING_VECTORS"), "{log}");
    }

    /// A matrix varying's later columns are unnamed and follow the first:
    /// with a vec2 packed before the mat2 in the vertex shader, the
    /// fragment shader's two columns read dwords 6 and 8, not their own
    /// packing's 4 and 6.
    #[cfg(not(feature = "gpu-vivante"))]
    #[test]
    fn a_matrix_varyings_later_columns_follow_its_first() {
        let v = |name: &[u8], loc: u8, comps: u8, off: u8| {
            let mut x = ShcVarying::ZERO;
            set_name(&mut x.name, name);
            x.location = loc;
            x.components = comps;
            x.vtxout_off = off;
            x
        };
        let mut vs = ShcShader::ZERO;
        vs.varyings[0] = v(b"a", 0, 2, 4);
        vs.varyings[1] = v(b"m", 1, 2, 6);
        vs.varyings[2] = v(b"", 2, 2, 8);
        vs.num_varyings = 3;
        vs.vs_output_size = 10;
        let mut fs = ShcShader::ZERO;
        fs.varyings[0] = v(b"m", 0, 2, 4);
        fs.varyings[1] = v(b"", 1, 2, 6);
        fs.num_varyings = 2;
        // SAFETY: two valid shaders on this stack frame.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, 0, "{log}");
        assert_eq!((fs.varyings[0].vtxout_off, fs.varyings[1].vtxout_off), (6, 8));
    }

    /// 31 characters: the most a 32-byte field holds, a name that fills it.
    const FULL: &[u8] = b"qt_SomeVeryLongMapName_uv_coord";

    /// A name that fills its field is no longer refused: a shader with no
    /// record (a table shader, as these) has every field whole (its
    /// generator refuses a longer name), and one of ours keeps every longer
    /// name beside its record, which `shaderc::varying_name` reads
    /// (tests/long_io_names.rs links them through the GL API). Both GPUs'
    /// link arms pair on the whole name.
    #[test]
    fn a_varying_that_fills_its_field_links_and_pairs() {
        assert_eq!(FULL.len(), 31);
        #[cfg(not(feature = "gpu-vivante"))]
        let (vs, mut fs) = {
            let mut vs = with_varying(b"v_other");
            vs.varyings[1] = vs.varyings[0];
            set_name(&mut vs.varyings[1].name, FULL);
            vs.varyings[1].vtxout_off = 6;
            vs.num_varyings = 2;
            vs.vs_output_size = 8;
            (vs, with_varying(FULL))
        };
        #[cfg(feature = "gpu-vivante")]
        let (vs, mut fs) = {
            let (mut vs, mut fs) = viv_pair(2, 4);
            set_name(&mut vs.viv.out[1].name, FULL);
            set_name(&mut fs.viv.in_[0].name, FULL);
            fs.viv.num_in = 1;
            (vs, fs)
        };
        // SAFETY: both shaders outlive the call and hold no uniform table.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, 0, "{log}");
        #[cfg(not(feature = "gpu-vivante"))]
        assert_eq!(fs.varyings[0].vtxout_off, 6, "the input pairs with the output of its name");
        #[cfg(feature = "gpu-vivante")]
        assert_eq!(fs.viv.vs_reg_of_in[0], 2, "the input pairs with the output of its name");
    }

    /// A uniform or an attribute whose name fills its field no longer
    /// fails the link: nothing at the link reads those names.
    #[test]
    fn a_uniform_or_an_attribute_that_fills_its_field_links() {
        let name = b"ubDirectionalLights.directionalLights[0].dimensionsInvertedXXXX";
        assert_eq!(name.len(), 63);
        let tab = [uniform(name)];
        let mut vs = with_attrib(FULL);
        vs.uniforms = tab.as_ptr();
        vs.num_uniforms = 1;
        let mut fs = ShcShader::ZERO;
        // SAFETY: `tab` outlives the call, and vs/fs are distinct.
        let (rc, log) = unsafe { run(&vs, &mut fs) };
        assert_eq!(rc, 0, "{log}");
    }
}
