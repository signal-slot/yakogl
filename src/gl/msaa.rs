// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The multisample renderbuffer rules of ES 3.0 as pure functions
//! (docs/notes/es3-msaa-renderbuffers.md, (a) and (b) items 1-3 and 10).
//!
//! Each takes the back end's `max_samples` (below 4 = single-sampled only;
//! 4 or more = the counts of [`sample_counts`]) as a plain argument, so the rules are tested without a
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

/// The sample count of a 4x renderbuffer: the smallest count a back end with
/// the capability keeps (ES 3.0 requires GL_MAX_SAMPLES >= 4).
pub(crate) const MS_SAMPLES: u32 = 4;

/// Most pixels a 4x renderbuffer may have (64 MiB of samples at RGBA8, note
/// (b)3). A count above 4 gets the same budget of samples, so its cap in
/// pixels shrinks in proportion ([`oom`]).
pub(crate) const MS_MAX_PIXELS: u64 = 2048 * 2048;

/// The largest count the GL core can keep: a renderbuffer's and a draw's
/// sample count are `u8` (`GlesDraw::samples`). A back end that says more is
/// taken at this.
pub(crate) const MS_MAX_COUNT: u32 = u8::MAX as u32;

/// Room for the counts [`sample_counts`] lists: the maximum itself and the
/// powers of two from 4 below it (4..=128 under [`MS_MAX_COUNT`]).
const COUNTS_CAP: usize = 8;

/// The sample counts of a format, largest first, kept without allocating
/// (the library is `no_std` without `alloc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SampleCounts {
    counts: [i32; COUNTS_CAP],
    len: usize,
}

impl SampleCounts {
    const NONE: Self = Self { counts: [0; COUNTS_CAP], len: 0 };

    fn push(&mut self, n: u32) {
        self.counts[self.len] = n as i32;
        self.len += 1;
    }

    /// The counts, largest first.
    pub(crate) fn as_slice(&self) -> &[i32] {
        &self.counts[..self.len]
    }
}

/// The counts a back end with `max` samples keeps for a multisampled
/// renderbuffer, largest first: `max` itself (at most [`MS_MAX_COUNT`]), then
/// every power of two below it down to 4. 4 gives {4}, 8 {8, 4}, 16 {16, 8,
/// 4}, 6 {6, 4}. Below 4 there are none (the capability is off).
pub(crate) fn sample_counts(max: u32) -> SampleCounts {
    let mut out = SampleCounts::NONE;
    let max = max.min(MS_MAX_COUNT);
    if max < MS_SAMPLES {
        return out;
    }
    out.push(max);
    let mut p = MS_SAMPLES;
    while p * 2 < max {
        p *= 2;
    }
    /* p is the largest power of two below max (or 4 when max <= 8) */
    while p >= MS_SAMPLES {
        if p < max {
            out.push(p);
        }
        p /= 2;
    }
    out
}

/// The samples the back end keeps for a multisampled renderbuffer: the
/// current table's `YakoglBackend.max_samples` (0 = only single-sampled
/// storage, 4 or more), 0 with no table installed. Every real back end says 0 until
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
/// stores both draw one sample, and a 4x (8x) object draws 4 (8).
pub(crate) fn draw_samples(attached: u8) -> u8 {
    attached.max(1)
}

/// GL_MAX_SAMPLES: never below 1, whatever the back end keeps, and the
/// first count GL_SAMPLES lists ([`sample_counts`]).
pub(crate) fn max_samples_query(max: u32) -> i32 {
    max.clamp(1, MS_MAX_COUNT) as i32
}

/// The `GL_RENDERBUFFER_SAMPLES` glRenderbufferStorageMultisample stores for
/// a request, or the error it raises (ES 3.0 4.4.2). `integer_format` is the
/// ES 3.0 colour-renderable integer class, which has no multisampled storage.
///
/// With `max` 4 or more, 1..=max rounds up to the smallest of
/// [`sample_counts`] that holds the request (ES 3.0 4.4.2.1 allows "at
/// least"): 3 gives 4 and 5 gives 8 on a back end of 8. With `max` below 4 a
/// request of 1 keeps what the code stores today (1: sample buffers for
/// completeness, one sample in fact); any larger count is refused as today.
pub(crate) fn stored_samples(requested: i32, max: u32, integer_format: bool) -> Result<u32, GLenum> {
    if requested < 0 {
        return Err(GL_INVALID_VALUE);
    }
    let requested = requested as u32;
    if requested == 0 {
        return Ok(0);
    }
    let max = max.min(MS_MAX_COUNT);
    if requested > max.max(1) || integer_format {
        return Err(GL_INVALID_OPERATION);
    }
    if max < MS_SAMPLES {
        return Ok(1);
    }
    /* the list descends from max, which holds every request up to here */
    let up = sample_counts(max).as_slice().iter().rev().map(|&n| n as u32).find(|&n| n >= requested);
    Ok(up.unwrap_or(max))
}

/// Is a multisampled renderbuffer of this size GL_OUT_OF_MEMORY? Its samples
/// may not pass those of a 4x one of [`MS_MAX_PIXELS`].
pub(crate) fn oom(samples: u32, w: u32, h: u32) -> bool {
    let samples = u64::from(samples);
    samples > 1 && u64::from(w) * u64::from(h) * samples > MS_MAX_PIXELS * u64::from(MS_SAMPLES)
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
/// first ([`sample_counts`], led by GL_MAX_SAMPLES); GL_NUM_SAMPLE_COUNTS is
/// its length. With `max` below 4 a non-integer format lists the 1
/// [`stored_samples`] keeps (what the query answered before the back end had
/// a say); an integer format lists none (ES 3.0 6.1.15).
pub(crate) fn internalformat_sample_counts(internalformat: GLenum, max: u32, integer_format: bool) -> SampleCounts {
    let mut out = SampleCounts::NONE;
    if max >= MS_SAMPLES {
        if multisample_renderable(internalformat) {
            out = sample_counts(max);
        }
    } else if !integer_format {
        out.push(1);
    }
    out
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
        assert_eq!(max_samples_query(8), 8);
        assert_eq!(max_samples_query(u32::MAX), 255);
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
    fn internalformat_counts() {
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 4, false).as_slice(), &[4]);
        assert_eq!(internalformat_sample_counts(GL_DEPTH24_STENCIL8, 4, false).as_slice(), &[4]);
        assert_eq!(internalformat_sample_counts(GL_RGBA8, 8, false).as_slice(), &[8, 4]);
        assert!(internalformat_sample_counts(GL_R32F, 4, false).as_slice().is_empty());
        assert!(internalformat_sample_counts(GL_RGBA8UI, 4, true).as_slice().is_empty());
        assert!(internalformat_sample_counts(GL_RGBA8UI, 8, true).as_slice().is_empty());
    }

    #[test]
    fn counts_descend_from_max() {
        assert!(sample_counts(0).as_slice().is_empty());
        assert!(sample_counts(3).as_slice().is_empty());
        assert_eq!(sample_counts(4).as_slice(), &[4]);
        assert_eq!(sample_counts(6).as_slice(), &[6, 4]);
        assert_eq!(sample_counts(8).as_slice(), &[8, 4]);
        assert_eq!(sample_counts(16).as_slice(), &[16, 8, 4]);
        assert_eq!(sample_counts(u32::MAX).as_slice(), &[255, 128, 64, 32, 16, 8, 4]);
        for max in 4..=300 {
            let c = sample_counts(max);
            let v = c.as_slice();
            assert_eq!(v[0], max_samples_query(max), "{max}");
            assert!(v.windows(2).all(|w| w[0] > w[1]), "{max}: {v:?}");
            assert_eq!(*v.last().unwrap(), 4, "{max}");
        }
    }

    #[test]
    fn stored_samples_round_up_to_a_listed_count() {
        for max in 4..=300u32 {
            let counts = sample_counts(max);
            for n in 1..=max.min(MS_MAX_COUNT) {
                let s = stored_samples(n as i32, max, false).unwrap();
                assert!(s >= n && counts.as_slice().contains(&(s as i32)), "max {max} request {n} stored {s}");
            }
            assert_eq!(stored_samples(max.min(MS_MAX_COUNT) as i32 + 1, max, false), Err(GL_INVALID_OPERATION));
        }
        assert_eq!(stored_samples(3, 8, false), Ok(4));
        assert_eq!(stored_samples(5, 8, false), Ok(8));
        assert_eq!(stored_samples(8, 8, false), Ok(8));
        assert_eq!(stored_samples(9, 8, false), Err(GL_INVALID_OPERATION));
        assert_eq!(stored_samples(9, 16, false), Ok(16));
    }

    #[test]
    fn oom_budget_scales_with_samples() {
        assert!(!oom(8, 2048, 1024));
        assert!(oom(8, 2048, 1025));
        assert!(!oom(16, 1024, 1024));
        assert!(oom(16, 1025, 1024));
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
