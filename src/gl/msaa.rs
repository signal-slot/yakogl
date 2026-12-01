// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The multisample renderbuffer rules of ES 3.0 as pure functions
//! (docs/notes/es3-msaa-renderbuffers.md, (a) and (b) items 1-3 and 10).
//!
//! Each takes the back end's `max_samples` (0 or 1 = single-sampled only,
//! 2 or more = the samples it keeps) as a plain argument, so the rules are tested without a
//! context. GL_MAX_SAMPLES (state.rs) asks [`max_samples_query`],
//! glRenderbufferStorageMultisample [`stored_samples`] and [`oom`],
//! glGetInternalformativ [`internalformat_sample_counts`] and the framebuffer
//! completeness check [`attachments_complete`] (framebuffer.rs), all with
//! [`backend_max_samples`], the current back end table's `max_samples`.
//! [`draw_samples`] is what a draw into a framebuffer object hands the back
//! end (`GlesDraw::samples`).

use super::consts::*;
use super::framebuffer::renderbuffer_surf_format;
use super::types::GLenum;
use crate::backend;

/// The sample count of a 4x renderbuffer: the fewest a back end keeps, and
/// what requests of 1..=4 store.
pub(crate) const MS_SAMPLES: u32 = 4;

/// Most pixels a multisampled renderbuffer may have: its samples are four
/// times the surface per attachment (64 MiB at RGBA8), note (b)3.
pub(crate) const MS_MAX_PIXELS: u64 = 2048 * 2048;

/// The samples the back end keeps for a multisampled renderbuffer: the
/// current table's `YakoglBackend.max_samples` (0 or 1 = only single-sampled
/// storage, 2 or more = the most it keeps; ES 3.0's minimum of 4 is the back
/// end's business, the GL core reports what it says), 0 with no table installed. Every real back end says 0 until
/// its own item turns the capability on; host tests swap in a table that
/// says 4.
pub(crate) fn backend_max_samples() -> u32 {
    // SAFETY: g_backend is null or points at a static table (a back end's,
    // or a host test's, swapped in while the tests are serialised).
    unsafe { backend::g_backend.as_ref() }.map_or(0, |t| t.max_samples)
}

/// `GlesDraw::samples` of a draw into a framebuffer object whose attachments
/// share `attached` samples ([`attachments_complete`]): at least 1, so a
/// single-sample object (0) and the 1 a back end without the capability
/// stores both draw one sample, and a 4x object draws 4.
pub(crate) fn draw_samples(attached: u8) -> u8 {
    attached.max(1)
}

/// GL_MAX_SAMPLES: never below 1, whatever the back end keeps.
pub(crate) fn max_samples_query(max: u32) -> i32 {
    max.max(1) as i32
}

/// The `GL_RENDERBUFFER_SAMPLES` glRenderbufferStorageMultisample stores for
/// a request, or the error it raises (ES 3.0 4.4.2). `integer_format` is the
/// ES 3.0 colour-renderable integer class, which has no multisampled storage.
///
/// With `max` at least 2, 1..=max gives the smallest count of
/// [`supported_counts`] that is at least the request (ES 3.0 4.4.2.1 allows
/// "at least"): with `max` 4, 1..=4 gives 4; on a back end that keeps 8,
/// 5..=8 gives 8; on one that keeps 2, 1..=2 gives 2. With `max` 0 or 1 a
/// request of 1 stores 1 (sample buffers for completeness, one sample in
/// fact); past `max` (at least 1) is refused.
pub(crate) fn stored_samples(requested: i32, max: u32, integer_format: bool) -> Result<u32, GLenum> {
    if requested < 0 {
        return Err(GL_INVALID_VALUE);
    }
    let requested = requested as u32;
    if requested == 0 {
        return Ok(0);
    }
    if requested > max.max(1) || integer_format {
        return Err(GL_INVALID_OPERATION);
    }
    if max < 2 {
        return Ok(1);
    }
    /* the smallest listed count at least the request; `max` leads the list
     * and is at least the request, so there is one */
    Ok(supported_counts(max).filter(|&c| c >= requested).last().unwrap_or(max))
}

/// The sample counts a back end that keeps `max` (at least 2) samples
/// supports, largest first: `max` itself, then every power of two below it
/// from 4 up, or from 2 up when `max` is below 4 (8 gives {8, 4}, 4 gives
/// {4}, 6 gives {6, 4}, 3 gives {3, 2}, 2 gives {2}).
fn supported_counts(max: u32) -> impl Iterator<Item = u32> {
    let floor = if max >= MS_SAMPLES { MS_SAMPLES } else { 2 };
    let below = (0..32).rev().map(|b| 1u32 << b).filter(move |&p| p >= floor && p < max);
    core::iter::once(max).chain(below)
}

/// What glGetInternalformativ GL_SAMPLES lists: up to 32 counts, largest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SampleCounts {
    counts: [i32; 32],
    len: usize,
}

impl SampleCounts {
    fn from_iter(it: impl Iterator<Item = u32>) -> Self {
        let mut s = SampleCounts { counts: [0; 32], len: 0 };
        for n in it.take(32) {
            s.counts[s.len] = n.min(i32::MAX as u32) as i32;
            s.len += 1;
        }
        s
    }

    /// The counts, largest first.
    pub(crate) fn as_slice(&self) -> &[i32] {
        &self.counts[..self.len]
    }
}

/// Is a multisampled renderbuffer of this size GL_OUT_OF_MEMORY?
pub(crate) fn oom(samples: u32, w: u32, h: u32) -> bool {
    samples > 1 && u64::from(w) * u64::from(h) > MS_MAX_PIXELS
}

/// Can a renderbuffer of this format have samples? The ES 3.0 colour list
/// and the depth/stencil formats, plus the half-float names the back end
/// draws single-sampled; the 32F ones stay out (note (b)2). Integer formats
/// are out: ES 3.0 has no multisample integer format.
pub(crate) fn multisample_renderable(internalformat: GLenum) -> bool {
    match internalformat {
        GL_RGBA8
        | GL_SRGB8_ALPHA8
        | GL_RGB10_A2
        | GL_RGB8
        | GL_RGB565
        | GL_RGBA4
        | GL_RGB5_A1
        | GL_R8
        | GL_RG8
        | GL_DEPTH_COMPONENT16
        | GL_DEPTH_COMPONENT24
        | GL_DEPTH_COMPONENT32F
        | GL_DEPTH24_STENCIL8
        | GL_DEPTH32F_STENCIL8
        | GL_STENCIL_INDEX8 => true,
        GL_RGBA16F | GL_RGB16F | GL_RG16F | GL_R16F => {
            backend::rt_format_drawable(renderbuffer_surf_format(internalformat))
        }
        _ => false,
    }
}

/// glGetInternalformativ GL_SAMPLES: the counts the format supports, largest
/// first ([`supported_counts`], led by `max`); GL_NUM_SAMPLE_COUNTS is its
/// length. With `max` 0 or 1 a
/// non-integer format lists the 1 [`stored_samples`] keeps (what the query
/// answered before the back end had a say); an integer format lists none
/// (ES 3.0 6.1.15).
pub(crate) fn internalformat_sample_counts(internalformat: GLenum, max: u32, integer_format: bool) -> SampleCounts {
    if max >= 2 {
        if multisample_renderable(internalformat) {
            SampleCounts::from_iter(supported_counts(max))
        } else {
            SampleCounts::from_iter(core::iter::empty())
        }
    } else if integer_format {
        SampleCounts::from_iter(core::iter::empty())
    } else {
        SampleCounts::from_iter(core::iter::once(1))
    }
}

/// Completeness (GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE): every attachment has
/// the same count, a texture counting 0.
pub(crate) fn attachments_complete(mut samples: impl Iterator<Item = u32>) -> bool {
    let Some(first) = samples.next() else { return true };
    samples.all(|s| s == first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_query_is_at_least_one() {
        assert_eq!(max_samples_query(0), 1);
        assert_eq!(max_samples_query(1), 1);
        assert_eq!(max_samples_query(4), 4);
    }

    #[test]
    fn stored_samples_negative_is_invalid_value() {
        for max in [0, 4] {
            assert_eq!(stored_samples(-1, max, false), Err(GL_INVALID_VALUE));
            assert_eq!(stored_samples(-1, max, true), Err(GL_INVALID_VALUE));
        }
    }

    #[test]
    fn stored_samples_zero_is_zero() {
        for max in [0, 4] {
            assert_eq!(stored_samples(0, max, false), Ok(0));
            assert_eq!(stored_samples(0, max, true), Ok(0));
        }
    }

    #[test]
    fn stored_samples_rounds_up_to_four() {
        for n in 1..=4 {
            assert_eq!(stored_samples(n, 4, false), Ok(4));
        }
    }

    #[test]
    fn stored_samples_past_max_is_invalid_operation() {
        assert_eq!(stored_samples(5, 4, false), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(8, 4, false), Err(GL_INVALID_OPERATION));
    }

    #[test]
    fn stored_samples_max_zero_keeps_todays_behaviour() {
        assert_eq!(stored_samples(1, 0, false), Ok(1));
        assert_eq!(stored_samples(2, 0, false), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(4, 0, false), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(1, 0, true), Err(GL_INVALID_OPERATION));
    }

    #[test]
    fn stored_samples_integer_format_is_invalid_operation() {
        assert_eq!(stored_samples(1, 4, true), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(4, 4, true), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(8, 4, true), Err(GL_INVALID_OPERATION));
    }

    #[test]
    fn oom_needs_samples_and_more_than_the_cap() {
        assert!(!oom(0, 4096, 4096));
        assert!(!oom(1, 4096, 4096));
        assert!(!oom(4, 2048, 2048));
        assert!(oom(4, 2049, 2048));
        assert!(oom(4, 4096, 4096));
        assert!(!oom(4, 0, 4096));
    }

    #[test]
    fn renderable_formats() {
        for f in [
            GL_RGBA8,
            GL_SRGB8_ALPHA8,
            GL_RGB10_A2,
            GL_RGB8,
            GL_RGB565,
            GL_RGBA4,
            GL_RGB5_A1,
            GL_R8,
            GL_RG8,
            GL_DEPTH_COMPONENT16,
            GL_DEPTH_COMPONENT24,
            GL_DEPTH_COMPONENT32F,
            GL_DEPTH24_STENCIL8,
            GL_DEPTH32F_STENCIL8,
            GL_STENCIL_INDEX8,
            GL_RGBA16F,
            GL_RGB16F,
            GL_RG16F,
            GL_R16F,
        ] {
            assert!(multisample_renderable(f), "{f:#x}");
        }
        for f in [GL_R32F, GL_R11F_G11F_B10F, GL_R8I, GL_RGBA8UI, GL_RGB10_A2UI, GL_RGBA32F, GL_RGBA, GL_NONE] {
            assert!(!multisample_renderable(f), "{f:#x}");
        }
    }

    #[test]
    fn sample_counts() {
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 4, false).as_slice(), &[4]);
        assert_eq!(internalformat_sample_counts(GL_DEPTH24_STENCIL8, 4, false).as_slice(), &[4]);
        assert!(internalformat_sample_counts(GL_R32F, 4, false).as_slice().is_empty());
        assert!(internalformat_sample_counts(GL_RGBA8UI, 4, true).as_slice().is_empty());
    }

    #[test]
    fn sample_counts_follow_max_above_four() {
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 8, false).as_slice(), &[8, 4]);
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 16, false).as_slice(), &[16, 8, 4]);
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 6, false).as_slice(), &[6, 4]);
        assert!(internalformat_sample_counts(GL_RGBA8UI, 8, true).as_slice().is_empty());
    }

    #[test]
    fn stored_samples_round_up_to_a_listed_count() {
        for max in [6u32, 8, 16] {
            let listed = internalformat_sample_counts(GL_RGBA8, max, false);
            for n in 1..=max as i32 {
                let got = stored_samples(n, max, false).unwrap();
                let want = listed.as_slice().iter().rev().find(|&&c| c >= n).copied().unwrap();
                assert_eq!(got as i32, want, "max {max} request {n}");
            }
            assert_eq!(stored_samples(max as i32 + 1, max, false), Err(GL_INVALID_OPERATION));
        }
    }

    #[test]
    fn sample_counts_follow_max_below_four() {
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 2, false).as_slice(), &[2]);
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 3, false).as_slice(), &[3, 2]);
        assert!(internalformat_sample_counts(GL_R32F, 2, false).as_slice().is_empty());
        assert!(internalformat_sample_counts(GL_RGBA8UI, 2, true).as_slice().is_empty());
    }

    #[test]
    fn stored_samples_below_four_round_up_to_a_listed_count() {
        for max in [2u32, 3] {
            let listed = internalformat_sample_counts(GL_RGBA8, max, false);
            for n in 1..=max as i32 {
                let got = stored_samples(n, max, false).unwrap();
                let want = listed.as_slice().iter().rev().find(|&&c| c >= n).copied().unwrap();
                assert_eq!(got as i32, want, "max {max} request {n}");
            }
            assert_eq!(stored_samples(max as i32 + 1, max, false), Err(GL_INVALID_OPERATION));
            assert_eq!(stored_samples(1, max, true), Err(GL_INVALID_OPERATION));
        }
        assert_eq!(stored_samples(1, 1, false), Ok(1));
        assert_eq!(stored_samples(2, 1, false), Err(GL_INVALID_OPERATION));
    }

    #[test]
    fn sample_counts_max_zero_keeps_todays_answer() {
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 0, false).as_slice(), &[1]);
        assert_eq!(internalformat_sample_counts(GL_R32F, 0, false).as_slice(), &[1]);
        assert!(internalformat_sample_counts(GL_RGBA8UI, 0, true).as_slice().is_empty());
    }

    #[test]
    fn draw_samples_is_at_least_one() {
        assert_eq!(draw_samples(0), 1);
        assert_eq!(draw_samples(1), 1);
        assert_eq!(draw_samples(4), 4);
    }

    #[test]
    fn completeness_compares_all_counts() {
        assert!(attachments_complete([].into_iter()));
        assert!(attachments_complete([0].into_iter()));
        assert!(attachments_complete([4, 4, 4].into_iter()));
        assert!(attachments_complete([0, 0].into_iter()));
        assert!(!attachments_complete([4, 0].into_iter()));
        assert!(!attachments_complete([0, 4].into_iter()));
        assert!(!attachments_complete([4, 4, 1].into_iter()));
    }
}
