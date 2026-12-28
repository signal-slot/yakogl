// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The descriptors a frame's draws repeat, packed once: most draws of a UI
//! have the Renderer States, the blend, the viewport and the samplers of a
//! draw shortly before. Mesa keeps the packed words with the object they come
//! from, or with the batch until a dirty bit says that they changed (Mesa
//! 26.2.1 src/gallium/drivers/panfrost/pan_cmdstream.c: a sampler is packed
//! when it is made, :200-214, and copied by a draw, :2043; a program's part of
//! the fragment Renderer State is packed with it, :4462, and merged by a draw,
//! :644-647; the viewport is made again when it is dirty, :3565-3566).
//!
//! There are no such objects here: a draw arrives as its whole state. So the
//! unpacked descriptor is the key and its bytes are what is kept. What the
//! draw writes, and where, is the same either way.

use super::super::frame::FrameError;
use super::super::genxml::pack::PackError;
use super::super::genxml::v7::{Blend, RendererState, Sampler, Viewport};

/// A descriptor as a key. Two that are equal have the same bytes but for a
/// zero's sign, which `==` does not see: a bit for each negative float that
/// is packed as a float.
pub trait Key: Copy + PartialEq {
    fn signs(&self) -> u32 {
        0
    }
}

fn signs_of(v: &[f32]) -> u32 {
    v.iter().fold(0, |b, f| b << 1 | u32::from(f.is_sign_negative()))
}

impl Key for RendererState {
    fn signs(&self) -> u32 {
        signs_of(&[self.depth_units, self.depth_factor, self.depth_bias_clamp])
    }
}

impl Key for Viewport {
    fn signs(&self) -> u32 {
        signs_of(&[self.minimum_x, self.minimum_y, self.maximum_x, self.maximum_y, self.minimum_z, self.maximum_z])
    }
}

impl Key for Blend {}
/* its floats are packed as fixed point, which has one zero */
impl Key for Sampler {}

/// The last `N` different descriptors `T` of `L` bytes.
#[derive(Clone, Copy, Debug)]
pub struct Last<T, const L: usize, const N: usize> {
    kept: [Option<(T, [u8; L])>; N],
    next: usize,
    /// The one given last, looked at first.
    last: usize,
}

impl<T: Copy, const L: usize, const N: usize> Default for Last<T, L, N> {
    fn default() -> Self {
        Last { kept: [None; N], next: 0, last: 0 }
    }
}

impl<T: Key, const L: usize, const N: usize> Last<T, L, N> {
    /// `v`'s bytes: the ones kept, or `pack`'s, which are then kept in place
    /// of the oldest. A descriptor that does not pack is not kept.
    pub fn get(&mut self, v: &T, pack: fn(&T) -> Result<[u8; L], PackError>) -> Result<[u8; L], FrameError> {
        for i in (0..N).map(|i| (self.last + i) % N) {
            if let Some((k, b)) = &self.kept[i] {
                if k == v && k.signs() == v.signs() {
                    self.last = i;
                    return Ok(*b);
                }
            }
        }
        let b = pack(v)?;
        self.kept[self.next] = Some((*v, b));
        self.last = self.next;
        self.next = (self.next + 1) % N;
        Ok(b)
    }
}

/// A frame's: a few of each, the number of programs and states a UI goes
/// back and forth between.
#[derive(Clone, Copy, Debug, Default)]
pub struct Packed {
    pub vertex: Last<RendererState, { RendererState::LENGTH }, 4>,
    pub fragment: Last<RendererState, { RendererState::LENGTH }, 4>,
    /// A draw has one a target.
    pub blend: Last<Blend, { Blend::LENGTH }, 4>,
    pub viewport: Last<Viewport, { Viewport::LENGTH }, 2>,
    pub sampler: Last<Sampler, { Sampler::LENGTH }, 4>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes are the packer's, for a descriptor seen before, a new one
    /// and one that went out; one that does not pack is refused each time.
    #[test]
    fn the_bytes_are_the_packers() {
        let mut p = Packed::default();
        let at = |x: u32| Viewport { scissor_maximum_x: x, ..Viewport::default() };
        for x in [1, 1, 2, 1, 3, 2, 1, 1 << 20, 1 << 20, 3] {
            match at(x).pack() {
                Ok(b) => assert_eq!(p.viewport.get(&at(x), Viewport::pack).unwrap(), b, "{x}"),
                Err(_) => assert!(p.viewport.get(&at(x), Viewport::pack).is_err(), "{x}"),
            }
        }
        assert!(at(1 << 20).pack().is_err());
    }

    /// The sign of a zero is in the bytes, so also in the key.
    #[test]
    fn a_negative_zero_is_another_descriptor() {
        let mut p = Packed::default();
        for z in [0.0, -0.0, 0.0] {
            let r = RendererState { depth_units: z, ..RendererState::default() };
            assert_eq!(p.fragment.get(&r, RendererState::pack).unwrap(), r.pack().unwrap(), "{z:?}");
            let v = Viewport { minimum_z: z, ..Viewport::default() };
            assert_eq!(p.viewport.get(&v, Viewport::pack).unwrap(), v.pack().unwrap(), "{z:?}");
        }
    }

    impl Key for u32 {}

    /// A kept descriptor is not packed again.
    #[test]
    fn a_kept_one_is_not_packed() {
        let mut l = Last::<u32, 1, 2>::default();
        let refuse: fn(&u32) -> Result<[u8; 1], PackError> =
            |_| Viewport { scissor_maximum_x: 1 << 20, ..Default::default() }.pack().map(|_| [0]);
        assert_eq!(l.get(&7, |v| Ok([*v as u8])).unwrap(), [7]);
        assert_eq!(l.get(&7, refuse).unwrap(), [7]);
        assert!(l.get(&8, refuse).is_err());
        assert_eq!(l.get(&7, refuse).unwrap(), [7]);
    }
}
