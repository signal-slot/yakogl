// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Allwinner's display engine 3.3 (DE33: H616, H618), as far as one picture
//! needs: mixer 0 blending one user-interface channel, 32 bits per pixel,
//! unscaled, onto one colour, into the TCON.
//!
//! No manual describes it (the H616 User Manual 1.0 has no DE chapter). Facts
//! from the mainline Linux drivers (GPL-2.0+: facts and file:line only,
//! nothing transcribed), drivers/gpu/drm/sun4i/ and drivers/clk/sunxi-ng/ of
//! the revision that has `sun50i_planes.c`: `sun8i_mixer.c`, `sun8i_mixer.h`,
//! `sun50i_planes.c`, `sun8i_ui_layer.c`, `ccu-sun8i-de2.c`; and what they
//! left in the registers of the running board, the golden dump
//! (docs/notes/orange-pi-zero-2w-hdmi.md).
//!
//! A register takes effect when it is written: the DE33 has no double buffer
//! to commit (`sun8i_mixer_commit` skips `GLOBAL_DBUFF` on it, :310-312).

use crate::mmio::Mmio;

/// The clock block (offsets from the DE's base), bit 0 mixer 0, bit 1
/// mixer 1: resets (deasserted when set), module clocks, bus gates
/// (ccu-sun8i-de2.c, the H616's descriptions).
pub mod clk {
    pub const RESET: usize = 0x00;
    pub const MOD: usize = 0x04;
    pub const BUS: usize = 0x08;
    pub const MIXER0: u32 = 1 << 0;
    /// Which channel feeds which mixer, and in which order
    /// (`SUNXI_DE33_DE_CHN2CORE_MUX_REG`, `..._PORT02CHN_MUX_REG`).
    pub const CHN2CORE: usize = 0x24;
    pub const PORT02CHN: usize = 0x28;
    pub const PORT12CHN: usize = 0x2c;
}

/// Linux's channel map (`sun50i_h616_planes_quirks`, sun50i_planes.c:18-28,
/// packed as `sun50i_planes_init_mapping` does, :108-138): mixer 0 has the
/// channels 0, 6, 7, mixer 1 has 1, 2, 8. A channel from 6 on is a user
/// interface channel; in the port words it counts from 8.
pub const PLANE_MAP: [u32; 3] = [0x0010_0014, 0x0000_0980, 0x0000_0a21];

/// The mixer's global block ("top"): `GLOBAL_CTL` bit 0 runs it, `STATUS`
/// is read only, `GLOBAL_SIZE`, `GLOBAL_CLK` bit 0 (sun8i_mixer.h:19-22,
/// sun8i_mixer.c:488-497).
pub mod top {
    pub const CTL: usize = 0x00;
    pub const STATUS: usize = 0x04;
    pub const SIZE: usize = 0x08;
    pub const CLK: usize = 0x0c;
    pub const RT_EN: u32 = 1;
}

/// The blender (sun8i_mixer.h, `SUN8I_MIXER_BLEND_*`): pipe n has its fill
/// colour, size and position at 0x10 x n from 0x04.
pub mod blend {
    pub const PIPE_CTL: usize = 0x00;
    pub const FCOLOR0: usize = 0x04;
    pub const INSIZE0: usize = 0x08;
    pub const COORD0: usize = 0x0c;
    pub const ROUTE: usize = 0x80;
    pub const BKCOLOR: usize = 0x88;
    pub const OUTSIZE: usize = 0x8c;
    pub const MODE0: usize = 0x90;
    pub const OUTCTL: usize = 0xfc;
    pub const PIPE_EN0: u32 = 1 << 8;
    pub const FILL_EN0: u32 = 1 << 0;
    /// Source over destination (`SUN8I_MIXER_BLEND_MODE_DEF`).
    pub const MODE_DEF: u32 = 0x0301_0301;
    /// The mixer's planes, each with a mode word.
    pub const PLANES: usize = 3;
}

/// A user-interface channel, its layer 0 (sun8i_ui_layer.h).
pub mod ui {
    pub const ATTR: usize = 0x00;
    pub const SIZE: usize = 0x04;
    pub const COORD: usize = 0x08;
    pub const PITCH: usize = 0x0c;
    pub const ADDR: usize = 0x10;
    pub const OVL_SIZE: usize = 0x88;
}

/// A layer's pixels, 32 bits each, without alpha; the discriminant is the
/// format's code (`SUN8I_MIXER_FBFMT_*`, sun8i_mixer.h:80-87, and the table of
/// DRM formats in sun8i_mixer.c). A code with alpha would let the background
/// through where a GPU's clear left alpha 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Format {
    /// Memory bytes B, G, R, X.
    Xrgb8888 = 4,
    /// Memory bytes R, G, B, X: GL's RGBA8 with its alpha ignored.
    Xbgr8888 = 5,
}

impl Format {
    pub fn from_code(code: u32) -> Option<Format> {
        [Format::Xrgb8888, Format::Xbgr8888].into_iter().find(|f| *f as u32 == code)
    }
}

/// The layer's attribute word: alpha FF (pixel mode, ignored without an alpha
/// channel), the format, enabled.
pub const fn attr(format: Format) -> u32 {
    0xff00_0000 | (format as u32) << 8 | 1
}

/// A picture in memory and where on the screen it is: `w` x `h` pixels at the
/// physical address `pa`, `pitch` bytes from line to line, the first line at
/// the top, its top left pixel at `x`, `y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub pa: u32,
    pub pitch: u32,
    pub w: u32,
    pub h: u32,
    pub x: u32,
    pub y: u32,
    pub format: Format,
}

impl Surface {
    /// Whether it lies inside a `w` x `h` screen, its lines do not overlap,
    /// and its pixels are aligned.
    pub fn fits(&self, w: u32, h: u32) -> bool {
        let inside = |at: u32, n: u32, of: u32| n != 0 && at.checked_add(n).is_some_and(|end| end <= of);
        inside(self.x, self.w, w)
            && inside(self.y, self.h, h)
            && self.pitch >= 4 * self.w
            && self.pitch.is_multiple_of(4)
            && self.pa.is_multiple_of(4)
            && self.pitch.checked_mul(self.h).is_some_and(|n| self.pa.checked_add(n).is_some())
    }
}

/// A size word: height - 1 in 31:16, width - 1 in 15:0 (`SUN8I_MIXER_SIZE`).
pub const fn size(w: u32, h: u32) -> u32 {
    (h - 1) << 16 | (w - 1)
}

/// A position word: y in 31:16, x in 15:0 (`SUN8I_MIXER_COORD`).
pub const fn coord(x: u32, y: u32) -> u32 {
    y << 16 | x
}

/// Mixer 0's reset released, then its bus gate and its module clock; the
/// other mixer's bits are kept.
pub fn clocks_on(m: &impl Mmio, clk: usize) {
    for reg in [clk::RESET, clk::BUS, clk::MOD] {
        m.modify32(clk + reg, clk::MIXER0, clk::MIXER0);
    }
}

/// [`clocks_on`] undone, in reverse.
pub fn clocks_off(m: &impl Mmio, clk: usize) {
    for reg in [clk::MOD, clk::BUS, clk::RESET] {
        m.modify32(clk + reg, clk::MIXER0, 0);
    }
}

/// Mixer 0 of the DE at `clk` running `w` x `h` of the colour `background`
/// (0xRRGGBB) with no layer: the channel map, the global block (`sun8i_mixer_init`, sun8i_mixer.c:482-520)
/// and the output size (`sun8i_mixer_mode_set`). The channels in `layers`
/// are turned off first.
///
/// The background colour is written without an alpha, not as Linux's opaque
/// black: the golden dump reads 0 although `sun8i_mixer_init` writes FF000000
/// (:500). Pipe 0's fill colour is the same one, opaque: no document says
/// which of the two shows beside a layer smaller than the screen.
pub fn mixer(m: &impl Mmio, clk: usize, top: usize, bld: usize, layers: &[usize], (w, h): (u32, u32), background: u32) {
    for (reg, v) in [clk::CHN2CORE, clk::PORT02CHN, clk::PORT12CHN].into_iter().zip(PLANE_MAP) {
        m.write32(clk + reg, v);
    }
    for l in layers {
        m.write32(l + ui::ATTR, 0);
    }
    m.write32(top + top::CTL, top::RT_EN);
    m.write32(top + top::CLK, 1);
    m.write32(bld + blend::BKCOLOR, background);
    m.write32(bld + blend::PIPE_CTL, blend::FILL_EN0);
    m.write32(bld + blend::FCOLOR0, 0xff00_0000 | background);
    for i in 0..blend::PLANES {
        m.write32(bld + blend::MODE0 + 4 * i, blend::MODE_DEF);
    }
    m.write32(top + top::SIZE, size(w, h));
    m.write32(bld + blend::OUTSIZE, size(w, h));
    m.write32(bld + blend::OUTCTL, 0);
}

/// A user-interface channel: its registers, its scaler's control word, and
/// its place in the mixer's row of [`PLANE_MAP`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub regs: usize,
    pub scaler: usize,
    pub port: u32,
}

/// `channel`'s layer 0 showing `s`, unscaled, as the blender's pipe 0
/// (`sun8i_ui_layer_atomic_update`, sun8i_ui_layer.c; `sun8i_mixer_commit`,
/// sun8i_mixer.c:283-308). The place on the screen is the blender's alone:
/// the layer's own position stays 0 inside an overlay of its size, as Linux
/// has it for a plane smaller than the screen.
///
/// The attributes come after the address: the layer is enabled last.
pub fn layer_on(m: &impl Mmio, bld: usize, channel: &Channel, s: &Surface) {
    let ch = channel.regs;
    m.write32(ch + ui::SIZE, size(s.w, s.h));
    m.write32(ch + ui::OVL_SIZE, size(s.w, s.h));
    m.write32(channel.scaler, 0);
    m.write32(ch + ui::COORD, 0);
    m.write32(ch + ui::PITCH, s.pitch);
    m.write32(ch + ui::ADDR, s.pa);
    m.write32(ch + ui::ATTR, attr(s.format));
    m.write32(bld + blend::COORD0, coord(s.x, s.y));
    m.write32(bld + blend::INSIZE0, size(s.w, s.h));
    m.write32(bld + blend::ROUTE, channel.port);
    m.write32(bld + blend::PIPE_CTL, blend::PIPE_EN0 | blend::FILL_EN0);
}

/// The shown layer's memory replaced by another of the same size, pitch and
/// format: one register, the one Linux gives a new buffer in
/// (`sun8i_ui_layer_update_buffer`, sun8i_ui_layer.c:122-146), with no commit
/// after it (above). When the DE takes it, at once or at the next frame's
/// start, is not documented; in the vertical blanking either is a whole frame.
pub fn layer_flip(m: &impl Mmio, channel: &Channel, pa: u32) {
    m.write32(channel.regs + ui::ADDR, pa);
}

/// The channel's layer off. The DE may still finish the line it reads: the
/// memory is free a frame later.
pub fn layer_off(m: &impl Mmio, bld: usize, ch: usize) {
    m.write32(ch + ui::ATTR, 0);
    m.write32(bld + blend::PIPE_CTL, blend::FILL_EN0);
}

/// The mixer stopped.
pub fn mixer_off(m: &impl Mmio, top: usize) {
    m.write32(top + top::CTL, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words from the channel lists, as sun50i_planes.c packs them: two
    /// bits per channel say its mixer (video channels from bit 0, interface
    /// channels from bit 16), four bits per port say its channel.
    #[test]
    fn the_plane_map_is_the_channel_lists_packed() {
        let lists = [[0u32, 6, 7], [1, 2, 8]];
        let mut core = 0;
        let mut ports = [0; 2];
        for (j, list) in (0u32..).zip(lists) {
            for (i, ch) in (0u32..).zip(list) {
                core |= j << if ch < 6 { ch * 2 } else { (ch - 6) * 2 + 16 };
                ports[j as usize] |= (if ch < 6 { ch } else { ch + 2 }) << (4 * i);
            }
        }
        assert_eq!(PLANE_MAP, [core, ports[0], ports[1]]);
    }

    #[test]
    fn a_size_word_is_height_then_width() {
        assert_eq!((size(1280, 720), size(1920, 1080)), (0x02cf_04ff, 0x0437_077f));
        assert_eq!(coord(608, 328), 0x0148_0260);
    }

    #[test]
    fn a_format_is_its_code() {
        assert_eq!((attr(Format::Xrgb8888), attr(Format::Xbgr8888)), (0xff00_0401, 0xff00_0501));
        assert_eq!([0, 1, 4, 5].map(Format::from_code), [None, None, Some(Format::Xrgb8888), Some(Format::Xbgr8888)]);
    }

    #[test]
    fn a_surface_off_the_screen_or_with_short_lines_does_not_fit() {
        let s = Surface { pa: 0x6201_7000, pitch: 256, w: 64, h: 64, x: 1216, y: 656, format: Format::Xbgr8888 };
        assert!(s.fits(1280, 720));
        for bad in [
            Surface { x: 1217, ..s },
            Surface { y: 657, ..s },
            Surface { x: u32::MAX, ..s },
            Surface { w: 0, ..s },
            Surface { h: 0, ..s },
            Surface { pitch: 252, ..s },
            Surface { pitch: 258, ..s },
            Surface { pa: 0x6201_7002, ..s },
            Surface { pa: 0xffff_ff00, ..s },
        ] {
            assert!(!bad.fits(1280, 720), "{bad:?}");
        }
    }
}
