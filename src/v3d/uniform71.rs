// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.

//! The 7.1 table's uniform stream fill (docs/notes/v3d71-gl-table.md).
//!
//! Pure over plain words, no `crate::` import. A program's uniform list is
//! `(contents, data)` pairs in the order the QPU code consumes them (the
//! 7.1 online compiler's `uniforms`, `tools/v3d/gltest-shaders71/*.json`).
//! The fill is the 4.2 contract (`driver/src/v3d/v3d_frame.c`,
//! `write_uniforms`; `driver/src/v3d/v3d_job71.c` is its C twin) with one
//! difference: the clipper's XY granularity is 64 on 7.1, 256 on 4.2.
//!
//! | contents | word |
//! |---|---|
//! | 0 `CONSTANT` | `data` |
//! | 1 `UNIFORM` | `gl_words[data]` (the stage's GL uniform block) |
//! | 2 `VIEWPORT_X_SCALE` | `scale[0] * 64` as f32 bits |
//! | 3 `VIEWPORT_Y_SCALE` | `scale[1] * 64` |
//! | 4 `VIEWPORT_Z_OFFSET` | `translate[2]` |
//! | 5 `VIEWPORT_Z_SCALE` | `scale[2]` |
//! | 0x10000 `FB_WPOS_Y_SCALE` | `wpos.y_scale`: -1.0 flipped (a window), 1.0 not (an FBO) |
//! | 0x10001 `FB_WPOS_Y_OFFSET` | `wpos.y_offset`: the framebuffer height flipped, 0.0 not |
//! | 0x10002 `FB_PNTC_Y_SCALE` | `wpos.y_scale` |
//! | 0x10003 `FB_PNTC_Y_OFFSET` | 1.0 flipped, 0.0 not |
//!
//! The four `FB_*` words are our own contents codes, outside Mesa's enum
//! (`driver/src/v3d/v3d_frame.h`): gl_FragCoord.y = FYCD * scale + offset
//! and gl_PointCoord.y = y_raw * scale + offset, Mesa st/mesa's
//! `STATE_FB_WPOS_Y_TRANSFORM` / `STATE_FB_PNTC_Y_TRANSFORM` XY pairs
//! (prog_statevars.c) for a GPU whose fragment origin is the upper left.
//! They are the words of the 4.2 writer `v3d_wpos_uniform()`
//! (`driver/src/v3d/v3d_frame.c`, shared with `v3d_job71.c`) from the same
//! [`Wpos`], with the same checks: `data` 0, the scale exactly 1.0 or -1.0,
//! and the offset the one that scale means (0.0, or the framebuffer height).
//! [`word_y`] and [`fill_y`] take the draw's [`Wpos`] and framebuffer height;
//! [`word`] and [`fill`] are the same with [`Wpos::ABSENT`], which refuses
//! the four words (the C writer refuses a zeroed `v3d_wpos` the same way).
//! A draw's fills use the `_y` forms: fill71 gives each draw
//! [`Wpos::gl`]`(flip_y, height)` of its framebuffer (also its job state's
//! `wpos`, which v3d_job71.c writes from), and backend71 predicts the
//! streams from that job state ([`Wpos::fb_height`]).
//!
//! Not only gl_FragCoord and gl_PointCoord reach these words: `dFdy`
//! scales its operand by `FB_WPOS_Y_SCALE` (Mesa's lower_ddy in
//! nir_lower_wpos_ytransform), and so does the per-face cube emulation of
//! an ES 2.0 cube sampled with LINEAR filters (`LodKey::cube_noseam`,
//! docs/v3d-noseamless-cube.md), whose level is computed from FDX/FDY of
//! the direction.
//!
//! Every other contents is a named [`Refusal`], never a 0 word. The clear
//! colour of the gl_test clear program is a `UNIFORM` list: the caller puts
//! the colour's four f32 bit patterns in `gl_words`.

/// Mesa's `enum quniform_contents` (src/v3d/ffi.rs, select.rs).
pub const CONSTANT: u32 = 0;
pub const UNIFORM: u32 = 1;
pub const VIEWPORT_X_SCALE: u32 = 2;
pub const VIEWPORT_Y_SCALE: u32 = 3;
pub const VIEWPORT_Z_OFFSET: u32 = 4;
pub const VIEWPORT_Z_SCALE: u32 = 5;
pub const TMU_CONFIG_P0: u32 = 40;
pub const TMU_CONFIG_P1: u32 = 41;
pub const TEXTURE_WIDTH: u32 = 44;
pub const TEXTURE_HEIGHT: u32 = 45;
pub const TEXTURE_DEPTH: u32 = 46;
pub const TEXTURE_ARRAY_SIZE: u32 = 47;
pub const FB_WPOS_Y_SCALE: u32 = 0x10000;
pub const FB_WPOS_Y_OFFSET: u32 = 0x10001;
pub const FB_PNTC_Y_SCALE: u32 = 0x10002;
pub const FB_PNTC_Y_OFFSET: u32 = 0x10003;

/// `devinfo->clipper_xy_granularity` at 7.1 (1/64 pixel).
pub const CLIPPER_XY_GRANULARITY: f32 = 64.0;

/// One uniform stream word to produce (`struct v3d_uniform`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub contents: u32,
    pub data: u32,
}

/// gallium's `pipe_viewport_state`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    pub scale: [f32; 3],
    pub translate: [f32; 3],
}

impl Viewport {
    /// A `w` x `h` pixel viewport with depth range `near..far`: scale `w/2`,
    /// `h/2`, `(far-near)/2`; Z translate `(far+near)/2` (the X and Y
    /// translates are not read by any uniform).
    pub fn new(w: u32, h: u32, near: f32, far: f32) -> Viewport {
        Viewport {
            scale: [w as f32 / 2.0, h as f32 / 2.0, (far - near) / 2.0],
            translate: [w as f32 / 2.0, h as f32 / 2.0, (far + near) / 2.0],
        }
    }
}

/// `struct v3d_wpos` (`driver/src/v3d/v3d_frame.h`, `ffi71::V3dWpos`):
/// gl_FragCoord.y = FYCD * y_scale + y_offset. All zero is absent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wpos {
    pub y_scale: f32,
    pub y_offset: f32,
}

impl Wpos {
    /// No transform given: the `FB_*` words are refused.
    pub const ABSENT: Wpos = Wpos { y_scale: 0.0, y_offset: 0.0 };

    /// `v3d_wpos_gl()` (`driver/src/v3d/v3d_frame.c`; `state::wpos` on the
    /// 4.2 Rust side): (-1.0, height) for a framebuffer whose first row in
    /// memory is the top of the picture (`flip_y`, a window), (1.0, 0.0)
    /// otherwise (an FBO).
    pub fn gl(flip_y: bool, fb_height: u32) -> Wpos {
        if flip_y {
            Wpos { y_scale: -1.0, y_offset: fb_height as f32 }
        } else {
            Wpos { y_scale: 1.0, y_offset: 0.0 }
        }
    }

    /// The framebuffer height this transform names, for a caller that
    /// holds a draw's transform but not its target (backend71's stream
    /// prediction from `V3dJob71State::wpos`): the offset of a flipped
    /// transform ([`Wpos::gl`]`(true, h)` is (-1.0, h)), 0 otherwise (an
    /// unflipped transform's words read no height). An offset that is no
    /// height gives 0, which [`fb_y_word`] then refuses. The job builder
    /// (`v3d_job71.c`, `v3d_wpos_uniform` with `j->t.height`) checks the
    /// offset against the job target's height.
    pub fn fb_height(&self) -> u32 {
        let h = self.y_offset;
        if self.y_scale == -1.0 && h >= 0.0 && h <= u32::MAX as f32 && (h as u32) as f32 == h {
            h as u32
        } else {
            0
        }
    }
}

/// Why a stream is not filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `UNIFORM` word `index` of a block of `count` words (or no block).
    UniformIndex { index: u32, count: usize },
    /// Texture size words (`textureSize`): the 7.1 texture state is P10.
    TextureSize { contents: u32 },
    /// TMU configuration words 0 and 1: the 7.1 texture state is P10.
    TmuConfig { contents: u32 },
    /// A `gl_FragCoord.y` / `gl_PointCoord.y` transform word, and the draw
    /// gave no transform ([`Wpos::ABSENT`]).
    FragCoordY { contents: u32 },
    /// A transform word whose `data` is not 0.
    FragCoordYData { contents: u32, data: u32 },
    /// A transform word, and the given [`Wpos`] is not (1.0, 0.0) or
    /// (-1.0, `fb_height`): the f32 bits of its scale and offset.
    FragCoordYTransform { contents: u32, y_scale: u32, y_offset: u32, fb_height: u32 },
    /// Any other contents.
    Unknown { contents: u32 },
    /// The output slice holds fewer words than the list.
    OutputTooSmall { need: usize, have: usize },
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Refusal::UniformIndex { index, count } => {
                write!(f, "uniform word {index} is outside the stage's {count}-word GL uniform block")
            }
            Refusal::TextureSize { contents } => {
                write!(f, "texture size uniform (contents {contents}): the 7.1 texture state is not written yet")
            }
            Refusal::TmuConfig { contents } => {
                write!(f, "TMU config uniform (contents {contents}): the 7.1 texture state is not written yet")
            }
            Refusal::FragCoordY { contents } => {
                write!(f, "gl_FragCoord/gl_PointCoord y transform (contents {contents:#x}): the draw gives no framebuffer y transform")
            }
            Refusal::FragCoordYData { contents, data } => {
                write!(f, "gl_FragCoord/gl_PointCoord y transform (contents {contents:#x}) with data {data:#x}, not 0")
            }
            Refusal::FragCoordYTransform { contents, y_scale, y_offset, fb_height } => write!(
                f,
                "gl_FragCoord/gl_PointCoord y transform (contents {contents:#x}): scale/offset f32 bits {y_scale:#x}/{y_offset:#x} are not (1, 0) or (-1, {fb_height})"
            ),
            Refusal::Unknown { contents } => write!(f, "uniform contents {contents:#x} is not supported on 7.1"),
            Refusal::OutputTooSmall { need, have } => write!(f, "uniform stream needs {need} words, room for {have}"),
        }
    }
}

/// One word of the stream, with no y transform ([`Wpos::ABSENT`]).
pub fn word(w: Word, vp: &Viewport, gl_words: &[u32]) -> Result<u32, Refusal> {
    word_y(w, vp, &Wpos::ABSENT, 0, gl_words)
}

/// The word of an `FB_WPOS_Y_*` or `FB_PNTC_Y_*` entry (`contents`,
/// `data`) for a framebuffer `fb_height` rows high: `v3d_wpos_uniform()`
/// (`driver/src/v3d/v3d_frame.c`).
pub fn fb_y_word(contents: u32, data: u32, wpos: &Wpos, fb_height: u32) -> Result<u32, Refusal> {
    if data != 0 {
        return Err(Refusal::FragCoordYData { contents, data });
    }
    if *wpos == Wpos::ABSENT {
        return Err(Refusal::FragCoordY { contents });
    }
    let offset = if wpos.y_scale == 1.0 {
        Some(0.0)
    } else if wpos.y_scale == -1.0 {
        Some(fb_height as f32)
    } else {
        None
    };
    if offset != Some(wpos.y_offset) {
        return Err(Refusal::FragCoordYTransform {
            contents,
            y_scale: wpos.y_scale.to_bits(),
            y_offset: wpos.y_offset.to_bits(),
            fb_height,
        });
    }
    let flipped = wpos.y_scale == -1.0;
    Ok(match contents {
        FB_WPOS_Y_SCALE | FB_PNTC_Y_SCALE => wpos.y_scale.to_bits(),
        FB_WPOS_Y_OFFSET => wpos.y_offset.to_bits(),
        FB_PNTC_Y_OFFSET => (if flipped { 1.0f32 } else { 0.0f32 }).to_bits(),
        c => return Err(Refusal::Unknown { contents: c }),
    })
}

/// One word of the stream for a draw whose y transform is `wpos` on a
/// framebuffer `fb_height` rows high.
pub fn word_y(w: Word, vp: &Viewport, wpos: &Wpos, fb_height: u32, gl_words: &[u32]) -> Result<u32, Refusal> {
    Ok(match w.contents {
        CONSTANT => w.data,
        UNIFORM => match gl_words.get(w.data as usize) {
            Some(&v) => v,
            None => return Err(Refusal::UniformIndex { index: w.data, count: gl_words.len() }),
        },
        VIEWPORT_X_SCALE => (vp.scale[0] * CLIPPER_XY_GRANULARITY).to_bits(),
        VIEWPORT_Y_SCALE => (vp.scale[1] * CLIPPER_XY_GRANULARITY).to_bits(),
        VIEWPORT_Z_OFFSET => vp.translate[2].to_bits(),
        VIEWPORT_Z_SCALE => vp.scale[2].to_bits(),
        TMU_CONFIG_P0 | TMU_CONFIG_P1 => return Err(Refusal::TmuConfig { contents: w.contents }),
        TEXTURE_WIDTH | TEXTURE_HEIGHT | TEXTURE_DEPTH | TEXTURE_ARRAY_SIZE => {
            return Err(Refusal::TextureSize { contents: w.contents });
        }
        FB_WPOS_Y_SCALE | FB_WPOS_Y_OFFSET | FB_PNTC_Y_SCALE | FB_PNTC_Y_OFFSET => {
            fb_y_word(w.contents, w.data, wpos, fb_height)?
        }
        c => return Err(Refusal::Unknown { contents: c }),
    })
}

/// Fill `out[..list.len()]` and return the word count. Nothing past the
/// first refusal is meaningful; the caller drops the stream.
pub fn fill(list: &[Word], vp: &Viewport, gl_words: &[u32], out: &mut [u32]) -> Result<usize, Refusal> {
    fill_y(list, vp, &Wpos::ABSENT, 0, gl_words, out)
}

/// [`fill`] for a draw whose y transform is `wpos` on a framebuffer
/// `fb_height` rows high ([`word_y`]).
pub fn fill_y(
    list: &[Word],
    vp: &Viewport,
    wpos: &Wpos,
    fb_height: u32,
    gl_words: &[u32],
    out: &mut [u32],
) -> Result<usize, Refusal> {
    if out.len() < list.len() {
        return Err(Refusal::OutputTooSmall { need: list.len(), have: out.len() });
    }
    for (o, w) in out.iter_mut().zip(list) {
        *o = word_y(*w, vp, wpos, fb_height, gl_words)?;
    }
    Ok(list.len())
}
