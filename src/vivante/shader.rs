// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2012-2017 Etnaviv Project
// The MIT part is derived from Mesa 26.2.1: the shader link follows etnaviv_shader.c, etnaviv_state.c,
// etnaviv_emit.c and etnaviv_translate.h in src/gallium/drivers/etnaviv/
// (Copyright (c) 2012-2017 Etnaviv Project). The upstream part
// stays under its licence (LICENSES/MIT.txt); our changes are Apache-2.0.
//! The shader half of a Vivante draw: which registers the two stages read and
//! write, where their code lives, and their uniforms.
//!
//! The GC7000 links the stages by register number, not by name: the fragment
//! shader reads its varyings from registers 1..N and the VS_OUTPUT map says
//! which vertex-shader output register feeds each one. The offline table holds
//! both halves plus the GLSL names ([`crate::shaderc::ShcViv`]), so linking is
//! a name match the same way the PowerVR offline backend does it.
//!
//! Both shaders' code sits in GPU memory and the shader processor fetches it
//! through its instruction cache; the uniforms are written straight into the
//! constant register file as command-stream words.

use crate::backend::{
    gles_surf_int_layout, gles_surf_is_integer, gles_surf_rt_class, GlesDraw, GlesTextureBind, GLES_SURF_R32F,
    GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D,
};
use crate::shaderc::{
    ShcShader, ShcViv, ShcVivRow, SHC_RT_RGBA8, SHC_VIV_CONST_LITERAL, SHC_VIV_CONST_SAMPLER_LOD_MAX,
    SHC_VIV_CONST_TEXRECT_SCALE_X, SHC_VIV_CONST_TEXRECT_SCALE_Y, SHC_VIV_CONST_TEXTURE_DEPTH,
    SHC_VIV_CONST_TEXTURE_HEIGHT, SHC_VIV_CONST_TEXTURE_WIDTH, SHC_VIV_CONST_UNIFORM, SHC_VIV_MAX_IO, SHC_VIV_NO_REG,
};

use super::cmd::GcCmd;
use super::regs::*;
use super::state::*;
use super::vs_window::{default_words, VsWindowWords};

/// Write one 8-bit lane of a packed register map ("four registers per word").
fn map_set8(map: &mut [u32], index: usize, value: u8) {
    map[index / 4] &= !(0xffu32 << (8 * (index % 4)));
    map[index / 4] |= (value as u32) << (8 * (index % 4));
}

/// Write one 2-bit lane ("sixteen per word"): the varying component use.
fn map_set2(map: &mut [u32], index: usize, value: u32) {
    map[index / 16] &= !(0x3u32 << (2 * (index % 16)));
    map[index / 16] |= (value & 0x3) << (2 * (index % 16));
}

/// Is fragment input row `i` the point coordinate (`gl_PointCoord`)?
fn is_point_coord_row(fs: &ShcShader, i: usize) -> bool {
    crate::shaderc::viv_in_name(fs, i) == crate::shaderc::SHC_VIV_POINT_COORD.as_bytes()
}

/// Does this fragment shader read `gl_PointCoord`? Mesa's etnaviv sets
/// PA_CONFIG's POINT_SPRITE_ENABLE for a point sprite and clears it when the
/// fragment shader reads no point coordinate (etnaviv_shader.c:197-198).
pub fn reads_point_coord(fs: &ShcShader) -> bool {
    (0..(fs.viv.num_in as usize).min(fs.viv.in_.len())).any(|i| is_point_coord_row(fs, i))
}

/// Write one 4-bit lane ("eight per word"): varying component counts and
/// interpolation modes.
fn map_set4(map: &mut [u32], index: usize, value: u8) {
    map[index / 8] &= !(0xfu32 << (4 * (index % 8)));
    map[index / 8] |= ((value & 0xf) as u32) << (4 * (index % 8));
}

/// The hardware's temporary registers per shader, from the hwdb row for this
/// part (`driver/rust/src/gpu/vivante/hw.rs` `DB`, galcore's `gc7000UL_6200`:
/// `temp_registers` = 64). `NUM_TEMPS` is six bits (`VIVS_VS_TEMP_REGISTER_CONTROL_NUM_TEMPS__MASK`
/// = 0x3f), so 63 is the largest count that can be expressed at all.
pub const GC_MAX_TEMPS: u32 = 63;

/// Refuse a shader that wants more temporaries than the part has.
///
/// This exists because the alternative was silent and catastrophic.
/// `temp_register_num()` masks with 0x3f, so a shader declaring 67 temporaries
/// was programmed as **3** — the hardware reserved three registers per thread
/// and the shader then wrote sixty-seven, walking into whatever the register
/// file held next. Nothing refused, nothing logged, and the two stages fail
/// differently: a fragment shader draws wrong pixels, a vertex shader corrupts
/// the state that drives the pipeline and the GPU stops.
///
/// The count is NOT simply `vs.temps`. `emit_shader_state` adds one per vertex
/// element the shader does not read, because each unread element has to be
/// pointed at a scratch register above the ones in use, so the programmed
/// value can exceed the shader's own temp count. Size the limit against the
/// value actually written, never against `vs.temps` alone.
///
/// A refusal names both numbers, because "too many registers" without the
/// requirement invites raising a limit by one and meeting it again.
pub fn check_temp_limits(d: &GcDraw, vs_temps: u32, fs_temps: u32) -> bool {
    let _ = d;
    let mut ok = true;
    for (stage, n) in [("vertex", vs_temps), ("fragment", fs_temps)] {
        if n > GC_MAX_TEMPS {
            glog_once!(
                "yakogl/vivante: the {} shader needs {} temporary registers; this part has {} \
                 (NUM_TEMPS is 6 bits). Refusing the draw: programming it would wrap to {} and \
                 the shader would write registers the hardware has not reserved.",
                stage,
                n,
                GC_MAX_TEMPS + 1,
                n & 0x3f
            );
            ok = false;
        }
    }
    ok
}

/// The fragment stage's colour output mode for a render target, the rule
/// etnaviv uses (`translate_output_mode`, `etnaviv_translate.h:446`, Mesa, MIT;
/// read and transcribed, never vendored):
///
/// ```text
/// bits = component_bits(fmt, RGB, 0);
/// if (bits == 32)            return COLOR_OUTPUT_MODE_UIF32;
/// if (!is_pure_integer(fmt)) return COLOR_OUTPUT_MODE_NORMAL;
/// ... integer modes ...
/// ```
///
/// The 32-bit test comes **before** the integer test, so a 32-bit float target
/// takes `UIF32`, not `NORMAL`. GL ES 2.0 has no pure-integer colour target, so
/// of the formats this backend renders to (`pe_color_format`, `backend.rs:201`)
/// only `R32F` reaches a mode other than `NORMAL`. It is reachable: a `GL_R32F`
/// FBO colour attachment becomes `GLES_SURF_R32F` (`gl/framebuffer.rs:352`) and
/// arrives here as the draw's target format.
///
/// This backend wrote `NORMAL` unconditionally until the per-draw state audit
/// against etnaviv (2026-09-22). No R32F draw has run on this part, so the
/// `UIF32` arm is transcribed, not measured.
///
/// The ES 3.0 integer targets (`backend.rs` `GC_INTEGER_RT_FORMATS`) take the
/// rest of the rule, on a HALTI5 core (this one, regs.rs):
///
/// ```text
/// if (bits == 10 || !halti5) return COLOR_OUTPUT_MODE_A2B10G10R10UI;
/// if (is_pure_sint(fmt)) return bits == 8 ? I8 : I16;
/// else                   return bits == 8 ? U8 : U16;
/// ```
///
/// so R32I/UI and RG32I/UI are `UIF32` by the width test, RGB10_A2UI is
/// `A2B10G10R10UI`, and the 8- and 16-bit ones `I8`/`I16`/`U8`/`U16` (values
/// `hw/state_3d.xml.h:130-136`). The shader's integer output is the
/// register's integer bits (the compiler converts nothing on the way out,
/// tests/es3_int_rt_gc.rs); the mode is what makes the pixel engine store
/// them as integers instead of reading them as a float colour. The integer
/// arms were written down from etnaviv_translate.h without a Mesa tree at
/// hand (int-rt-gc, docs/es3/int-rt-gc.md); the mode values are the rnndb
/// header's. Not measured: no integer draw has run on this part.
pub fn ps_color_output_mode(target_format: u8) -> u32 {
    if target_format == GLES_SURF_R32F {
        return GC_PS_OUTPUT_MODE_UIF32;
    }
    match gles_surf_int_layout(target_format) {
        None => GC_PS_OUTPUT_MODE_NORMAL,
        Some(l) if l.bits == 32 => GC_PS_OUTPUT_MODE_UIF32,
        Some(l) if l.bits == 10 => GC_PS_OUTPUT_MODE_A2B10G10R10UI,
        Some(l) => match (l.signed, l.bits) {
            (true, 8) => GC_PS_OUTPUT_MODE_I8,
            (true, _) => GC_PS_OUTPUT_MODE_I16,
            (false, 8) => GC_PS_OUTPUT_MODE_U8,
            (false, _) => GC_PS_OUTPUT_MODE_U16,
        },
    }
}

/// The fragment stage's render-target words of a draw: PS_OUTPUT_REG and
/// PS_OUTPUT_REG2 (each hardware target's output register, a byte each),
/// PS_CONTROL (RT_COUNT and the unorm saturates) and PS_CONTROL_EXT (each
/// target's output mode), from the draw's hardware target list
/// ([`super::backend::hw_target_list`]), and how many targets there are.
/// `output_reg[1]` is written only past four targets, which only a 128-bit
/// attachment's planes reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PsTargetWords {
    pub output_reg: [u32; 2],
    pub control: u32,
    pub control_ext: u32,
    pub targets: usize,
}

/// [`PsTargetWords`] of draw `gl` with fragment shader `fs`.
pub fn ps_target_words(gl: &GlesDraw, fs: &ShcViv) -> PsTargetWords {
    /* Which fragment register feeds each render target, a byte each. RT0 is
     * ps_color_out_reg; RT n the output row at FRAG_RESULT_DATA0 + n, which
     * a shader writing more than one colour lists (select). A target with no
     * row -- the clear shader, a shader that does not write output n -- takes
     * RT0's register: GL leaves an unwritten output undefined, and the clear
     * quad's one colour is what every target of a clear must get. */
    let rt0 = if fs.ps_color_out_reg == SHC_VIV_NO_REG { 0 } else { fs.ps_color_out_reg as u32 };
    /* hardware target rt draws GL slot hw.t[rt].slot: a slot with no target
     * is skipped (backend::hw_target_list), so its output goes nowhere. The
     * fragment output is the slot plus the draw buffers the GL core's list
     * dropped in front (glDrawBuffers({GL_NONE, ATT1}) draws output 1 into
     * target 0); a 128-bit attachment's B,A plane takes output 4 + k
     * (`HwTargets::output`), which the shift does not move. */
    let hw = super::backend::hw_target_list(gl);
    let shift = gl.targets[0].out_shift as usize;
    let mut output_reg = [rt0, 0];
    for rt in 0..hw.n {
        if rt == 0 && shift == 0 {
            continue; /* output 0 is ps_color_out_reg */
        }
        let want = 4 + hw.output(rt, shift);
        let row = fs.out[..(fs.num_out as usize).min(fs.out.len())].iter().find(|o| o.slot as usize == want);
        let reg = row.map_or(rt0, |o| o.reg as u32);
        let (w, b) = (rt / 4, rt % 4);
        output_reg[w] = (output_reg[w] & !(0xff << (8 * b))) | reg << (8 * b);
    }
    /* The render targets, each one's output saturated for the unorm formats
     * and in its own output mode (etnaviv_state.c:364-392). RT_COUNT(0) is
     * one target, and what disables the rest (etnaviv_state.c:405-406); a
     * plane is a target (etnaviv_state.c:389-391). */
    let mut control = ps_control_rt_count(hw.n as u32 - 1);
    let mut control_ext = 0;
    for (rt, t) in hw.list().iter().enumerate() {
        let format = super::backend::attachment_format(gl, t.slot);
        /* not an integer target: its class is RGBA8 too (no float variant),
         * but it is not unorm, and saturating would clamp the integers to
         * 0..1 (etnaviv saturates `util_format_is_unorm` only) */
        if (gles_surf_rt_class(format) == SHC_RT_RGBA8 && !gles_surf_is_integer(format))
            || crate::backend::gles_surf_is_srgb(format)
        {
            if rt < 4 {
                control |= ps_control_saturate_rt(rt as u32);
            } else {
                output_reg[1] |= GC_PS_OUTPUT_REG2_SATURATE_RT4 << (8 * (rt - 4));
            }
        }
        /* a 128-bit attachment's two planes: its format's mode, UIF32 */
        control_ext |= ps_output_mode(rt as u32, ps_color_output_mode(format));
    }
    PsTargetWords { output_reg, control, control_ext, targets: hw.n }
}

/// The varying rows a linked program moves from the vertex stage to the
/// fragment stage, and every map and count of them a draw programs
/// (docs/notes/gc-varying-packing.md). It reads only the two linked shaders:
/// [`emit_shader_state`] programs the hardware from it, and the host report
/// (`yakogl-precompile --describe`) prints it, so the two cannot differ.
#[derive(Clone, Copy)]
pub struct VaryingLink {
    /// The fragment shader's input rows, `rows[..varyings]`: each one input
    /// register and one vertex output. A packed row holds several varyings,
    /// a row of padding lanes it does not read.
    pub rows: [ShcVivRow; GC_MAX_VARYINGS],
    pub varyings: usize,
    /// VS_OUTPUT: position, one vertex output register per row (0 for a row
    /// the vertex shader does not write), then point size.
    pub vs_output: [u32; GC_VS_HALTI5_OUTPUT_LEN],
    /// Position, the rows, and point size when the shader writes it:
    /// VS_OUTPUT_COUNT and PA_VS_OUTPUT_COUNT.
    pub vs_output_count: u32,
    /// Where the point size sits in the output stream, in components.
    pub psize_component: u32,
    /// {PA,PS}_VARYING_NUM_COMPONENTS: four bits per row.
    pub num_components: [u32; 2],
    /// GL_HALTI5_SHADER_ATTRIBUTES: four bits of interpolation per varying
    /// component.
    pub interp: [u32; SHC_VIV_MAX_IO * 4 / 8],
    /// The components the rows hold.
    pub total_components: usize,
    /// GL_VARYING_COMPONENT_USE0..3.
    pub component_use: [u32; 4],
    /// SH_SPECIALS' PS_PCOORD_IN: the first component of gl_PointCoord, or
    /// [`GC_SH_SPECIALS_NO_PCOORD`].
    pub pcoord_in: u32,
}

impl VaryingLink {
    /// The rows of the linked pair `vs`, `fs` (`fs` filled by `link()`).
    pub fn of(vs: &ShcViv, fs: &ShcShader) -> Self {
        let mut l = VaryingLink {
            rows: [ShcVivRow { first: 0, end: 0, reg: 0, components: 0 }; GC_MAX_VARYINGS],
            varyings: 0,
            vs_output: [0; GC_VS_HALTI5_OUTPUT_LEN],
            vs_output_count: 0,
            psize_component: 0,
            num_components: [0; 2],
            /* four bits per varying COMPONENT: SHC_VIV_MAX_IO rows of four is 64
             * components, 8 of GL_HALTI5_SHADER_ATTRIBUTES' 16 words. It was 4 words
             * (32 components), and a program with nine vec4 varyings indexed past it
             * and panicked in the draw. */
            interp: [0; SHC_VIV_MAX_IO * 4 / 8],
            total_components: 0,
            component_use: [GC_VARYING_COMPONENT_USE_GENERIC; 4],
            pcoord_in: GC_SH_SPECIALS_NO_PCOORD,
        };
        for r in crate::shaderc::viv_rows(fs.viv.inputs()).take(GC_MAX_VARYINGS) {
            l.rows[l.varyings] = r;
            l.varyings += 1;
        }
        /* the vertex shader's outputs: position, then one per fragment-shader
         * varying row in the order the fragment shader reads them, then point
         * size */
        let mut out_index = 0usize;
        map_set8(&mut l.vs_output, out_index, vs.vs_pos_out_reg);
        out_index += 1;
        /* What the rasteriser puts in each component: GENERIC everywhere but
         * gl_PointCoord's two, which are the point coordinate (Mesa's etnaviv,
         * etna_link_shader; etnaviv_emit.c writes all four words on every shader
         * change). Written here only for a program that reads gl_PointCoord, and
         * once more -- all GENERIC -- on the first draw after one: a component
         * left marked would hand a later program's generic varying at that
         * position the point coordinate instead. Every other draw leaves the
         * registers alone, so a program without gl_PointCoord emits exactly the
         * stream it did before the registers were known. Its first component's
         * offset is what SH_SPECIALS' PS_PCOORD_IN names. */
        for i in 0..l.varyings {
            let row = l.rows[i];
            let reg = fs.viv.vs_reg_of_in[row.first];
            let pntc = is_point_coord_row(fs, row.first);

            map_set8(&mut l.vs_output, out_index, if reg == SHC_VIV_NO_REG { 0 } else { reg });
            out_index += 1;
            map_set4(&mut l.num_components, i, row.components);
            if pntc {
                l.pcoord_in = l.total_components as u32;
                map_set2(&mut l.component_use, l.total_components, GC_VARYING_COMPONENT_USE_POINTCOORD_X);
                map_set2(&mut l.component_use, l.total_components + 1, GC_VARYING_COMPONENT_USE_POINTCOORD_Y);
            }
            /* each varying's own interpolation, lane by lane */
            for e in &fs.viv.in_[row.first..row.end] {
                for _ in 0..e.components {
                    map_set4(&mut l.interp, l.total_components, e.interp);
                    l.total_components += 1;
                }
            }
        }
        l.vs_output_count = 1 + l.varyings as u32;
        /* Where the point size sits in the output stream, in components: after
         * position and the varyings, so it is this count -- before the point size
         * is counted in below. SH_SPECIALS wants that offset, while every other
         * register wants the count including the point size, which is the one
         * distinction Mesa draws between its VS_OUTPUT_COUNT and its
         * VS_OUTPUT_COUNT_PSIZE. */
        l.psize_component = l.vs_output_count * 4;
        if vs.vs_pointsize_out_reg != SHC_VIV_NO_REG {
            map_set8(&mut l.vs_output, out_index, vs.vs_pointsize_out_reg);
            l.vs_output_count += 1;
        }
        l
    }

    /// VS_HALTI5_OUTPUT_COUNT ([`vs_window_words`]).
    pub fn vs_halti5_output_count(&self) -> u32 {
        vs_window_words(self.vs_output_count).output_count
    }

    /// VS_HALTI5_UNK008A0 ([`vs_window_words`]).
    pub fn vs_halti5_unk008a0(&self) -> u32 {
        vs_halti5_unk008a0(self.vs_output_count)
    }

    /// PS_INPUT_COUNT's count: position and the rows, and `ms_extra` (1 for
    /// a 4x draw with gc_debug_msaa's etnaviv extras, else 0).
    pub fn ps_input_count(&self, ms_extra: u32) -> u32 {
        self.varyings as u32 + 1 + ms_extra
    }

    /// The fragment temporaries programmed (PS_TEMP_REGISTER_CONTROL's
    /// count): the shader's own, and never fewer than its input registers
    /// and one.
    pub fn ps_temps(&self, fs_temps: u16, ms_extra: u32) -> u32 {
        (fs_temps as u32 + ms_extra).max(self.varyings as u32 + 1 + ms_extra)
    }

    /// GL_VARYING_TOTAL_COMPONENTS: the components, rounded up to even.
    pub fn varying_total_components(&self) -> u32 {
        (self.total_components as u32 + 1) & !1
    }
}

/// PA_ATTRIBUTE_ELEMENT_COUNT's count: the fragment shader's varying rows.
pub fn pa_attribute_rows(fs: &ShcShader) -> u32 {
    crate::shaderc::viv_rows(fs.viv.inputs()).count() as u32
}

/// Emit the per-stage shader state. Returns **false** when the draw must be
/// refused -- today, only when a stage wants more temporaries than the part
/// has ([`check_temp_limits`]).
pub fn emit_shader_state(c: &mut GcCmd, d: &GcDraw) -> bool {
    let (vs, fs) = (&d.vs.viv, &d.fs.viv);
    let mut vs_input = [0u32; GC_VS_HALTI5_INPUT_LEN];

    /* The hardware wants one input per vertex element, so a shader that
     * declares MORE inputs than the draw binds elements cannot be mapped --
     * the surplus inputs would read registers nothing writes.
     *
     * etnaviv refuses this outright, and says why: "Number of vertex elements
     * determines number of VS inputs. Otherwise, the GPU crashes."
     * (`etnaviv_shader.c:357-365`, where `num_vs_inputs != ves->num_elements`
     * is a BUG() and a failed link.) We had no such check: the loop below
     * runs over the ELEMENTS, so surplus inputs were quietly left unmapped
     * and VS_INPUT_COUNT went out as the element count. Found by auditing our
     * per-draw state against etnaviv's.
     *
     * Refused rather than clamped, because the vendor driver's own comment
     * says the failure is a crash and not a wrong picture. */
    if vs.num_in as usize > d.num_elems as usize {
        glog_once!(
            "yakogl/vivante: the vertex shader declares {} inputs but the draw binds {} vertex \
             elements; the hardware requires one input per element. Refusing the draw.",
            vs.num_in,
            d.num_elems
        );
        return false;
    }

    /* the vertex shader's inputs, in vertex-element order, each into the
     * register its element names. There can be MORE elements than io rows:
     * a matrix attribute is one row and one element per column, column k
     * into register vi_reg + k (gl/draw.rs `vertex_inputs`). Every element is
     * one the shader declares, so none is surplus -- the old rule sent
     * elements past `num_in` to spare temporaries (etnaviv's
     * `num_vs_inputs - infile.num_reg + num_temps`, etnaviv_shader.c:367-368),
     * which put a matrix's columns 1.. where the shader never looks.
     *
     * The temporaries programmed must cover every register an element
     * writes: a column the shader never reads can sit above the count its
     * compiler reported, and the vertex fetch would write past NUM_TEMPS. */
    let mut vs_temps = d.vs.temps as u32;
    for (i, e) in d.elems.iter().enumerate().take((d.num_elems as usize).min(GC_MAX_VERTEX_ELEMENTS)) {
        let reg = e.vs_reg;
        vs_temps = vs_temps.max(reg as u32 + 1);
        map_set8(&mut vs_input, i, reg);
    }
    let mut vs_input_count = d.num_elems as u32;
    /* Written on EVERY draw, 0 when the shader takes no vertex or instance
     * id. It used to be written only when one did, so after the first
     * shader that used gl_VertexID the front end kept injecting ids into
     * that register for every later draw -- and every later client, since
     * the GPU keeps its state across processes. A register set and never
     * cleared is the class of leak gl_test 63 showed (2026-09-23). */
    let mut id_config = 0u32;
    if vs.vs_id_in_reg != SHC_VIV_NO_REG {
        map_set8(&mut vs_input, vs_input_count as usize, vs.vs_id_in_reg);
        vs_input_count += 1;
        id_config = GC_ID_CONFIG_VERTEX_ID_ENABLE
            | GC_ID_CONFIG_INSTANCE_ID_ENABLE
            | id_config_vertex_id_reg(vs.vs_id_in_reg as u32 * 4)
            | id_config_instance_id_reg(vs.vs_id_in_reg as u32 * 4 + 1);
    }
    c.state(GC_FE_HALTI5_ID_CONFIG, id_config);

    let link = VaryingLink::of(vs, d.fs);
    c.state(GC_VS_OUTPUT_COUNT, link.vs_output_count);
    c.state(
        GC_VS_INPUT_COUNT,
        vs_input_count_count(vs_input_count)
            | vs_input_count_unk8(vs.input_count_unk8 as u32)
            | if vs.vs_id_in_reg != SHC_VIV_NO_REG { GC_VS_INPUT_COUNT_ID_ENABLE } else { 0 },
    );
    /* Both stages' counts are known here; refuse before programming either,
     * because a wrapped count is worse than no draw. */
    /* A 4x draw with gc_debug_msaa's etnaviv extras: one more input and one
     * more temporary (etnaviv_shader.c, PS_*_MSAA). */
    let ms_extra = super::backend::msaa_extras(d.gl) as u32;
    let fs_temps = link.ps_temps(d.fs.temps, ms_extra);
    if !check_temp_limits(d, vs_temps, fs_temps) {
        return false;
    }
    c.state(GC_VS_TEMP_REGISTER_CONTROL, temp_register_num(vs_temps));
    c.state(GC_VS_LOAD_BALANCING, super::knob_loop_hang::vs_load_balancing(vs.vs_load_balancing));
    c.state(GC_VS_HALTI5_OUTPUT_COUNT, link.vs_halti5_output_count());
    c.state(GC_VS_HALTI5_UNK008A0, link.vs_halti5_unk008a0());
    c.state_multi(vs_halti5_input(0), &vs_input[..4]);
    c.state_multi(vs_halti5_output(0), &link.vs_output);

    c.state_multi(pa_varying_num_components(0), &link.num_components);
    c.state(GC_PA_VS_OUTPUT_COUNT, link.vs_output_count);

    /* the fragment stage: one input per varying plus position */
    let words = ps_target_words(d.gl, fs);
    c.state(GC_PS_OUTPUT_REG, words.output_reg[0]);
    if words.targets > 4 {
        /* RT4..7: only a 128-bit attachment's planes get there (refused) */
        c.state(GC_PS_OUTPUT_REG2, words.output_reg[1]);
    }
    c.state(
        GC_PS_INPUT_COUNT,
        ps_input_count_count(link.ps_input_count(ms_extra))
            | ps_input_count_unk8(fs.input_count_unk8 as u32)
            | ps_input_count_dual16(),
    );
    c.state(GC_PS_TEMP_REGISTER_CONTROL, temp_register_num(fs_temps));
    c.state(GC_PS_CONTROL, words.control);
    c.state(GC_PS_CONTROL_EXT, words.control_ext);
    c.state_multi(ps_varying_num_components(0), &link.num_components);

    c.state(GC_GL_VARYING_TOTAL_COMPONENTS, link.varying_total_components());
    c.state(
        GC_GL_HALTI5_SH_SPECIALS,
        GC_SH_SPECIALS_BASE
            | sh_specials_vs_psize_out(if vs.vs_pointsize_out_reg != SHC_VIV_NO_REG {
                link.psize_component
            } else {
                0
            })
            | sh_specials_ps_pcoord_in(link.pcoord_in),
    );
    let marks = link.pcoord_in != GC_SH_SPECIALS_NO_PCOORD;
    if super::backend::component_use_needs_write(marks) {
        c.state_multi(GC_GL_VARYING_COMPONENT_USE0, &link.component_use[..2]);
        c.state(GC_GL_VARYING_COMPONENT_USE2, link.component_use[2]);
        c.state(GC_GL_VARYING_COMPONENT_USE3, link.component_use[3]);
    }
    if link.total_components != 0 {
        c.state_multi(gl_halti5_shader_attributes(0), &link.interp[..link.total_components.div_ceil(8)]);
    }
    true
}

/// The two vertex-window words, `VS_HALTI5_OUTPUT_COUNT` and
/// `VS_HALTI5_UNK008A0`, of a draw with `vs_output_count` vertex outputs (the
/// position, the varyings and the point size, as `VS_OUTPUT_COUNT`), for the
/// part the library is built for. Everything that gives one of them asks
/// here.
///
/// On the i.MX 8M Nano they are NXP's, from the chip's cache sizes
/// ([`vs_window`](super::vs_window), whose `DEFAULT_PARTS` names the parts).
/// On the others they are the ones [`vs_halti5_unk008a0`] describes, with
/// `SIZE` `count * 0x10`, unless the `[loop]` hang knob's modes 4, 5 and 8 (a
/// test knob, `knob_loop_hang`) ask for NXP's.
///
/// They follow the part, the output count and the knobs alone. The shader
/// state group's key has the shaders, which give the count, and the knobs.
pub fn vs_window_words(vs_output_count: u32) -> VsWindowWords {
    super::knob_loop_hang::vs_window(vs_output_count)
        .or_else(|| default_words(super::profile::ACTIVE, vs_output_count))
        .unwrap_or_else(|| VsWindowWords {
            output_count: vs_output_count | ((vs_output_count * 0x10) << 8),
            cache_config: unk008a0_word(
                vs_output_count,
                !cfg!(feature = "vivante-st") || super::knob_vs_out_quarter::on(),
            ),
        })
}

/// The `VS_HALTI5_UNK008A0` word of [`vs_window_words`]. What follows is the
/// word of the parts that do not take NXP's, the i.MX8MP and the STM32MP257F.
///
/// Mesa 26.3 names the word `VS_VERTEX_CACHE_CONFIG`. Its fields are A,
/// `ATTRIB_CACHE_SIZE` (bits 0-5); B, `VERTEX_BATCH_SIZE` (bits 12-18); and
/// C, `RESULT_WINDOW_SIZE` (bits 20-28), the vertex shader's result window.
/// A (0xe) and B (0x10) are Mesa etnaviv 26.2.1's
/// (`etnaviv_emit.c:140`, `0x0001000e | ((0x110/vs_output_count) << 20)`).
/// On the i.MX8MP's GC7000UL field C is Mesa's `0x110 / count` for one
/// output only; from two outputs on it is `0x44 / count` (at least 1), a
/// quarter of Mesa's ([`unk008a0_word`] with `quarter_c`). With `vivante-st`
/// (the STM32MP257F's GCNANOULTRA31_VIP2) the word is Mesa's for every
/// count. Both words were measured there too (gl_test 262 on the
/// STM32MP257F-DK,
/// tools/cts/log/2026-12-30-mp2-gltest-1a28d2f9-vsout): with Mesa's word the
/// vertex shader with 7 varyings was not much slower than the one with none,
/// unlike on the GC7000UL, so the part keeps Mesa's. The test knob
/// [`knob_vs_out_quarter`](super::knob_vs_out_quarter) (off by default) asks
/// for the quarter there, for a board A/B.
///
/// What C does on the GC7000UL was measured
/// (docs/notes/gc-vs-output-unk008a0.md, gl_test case 262 on the
/// Armadillo-X2). With Mesa's value a vertex shader with 7 varyings ran at
/// less than half the speed of the same shader with none, with or without
/// fragments, and for every shader length tried; with a quarter of it the
/// same draw was ALU-bound like the shader without varyings. An eighth
/// gained nothing more. VS_LOAD_BALANCING set to the one-output word changed
/// nothing. With one output a smaller C gained nothing in the vertex stage
/// and cost a fragment-heavy draw 1 to 2 %, so one output keeps Mesa's.
///
/// The i.MX8MP's words still differ from NXP's: for one output NXP's driver
/// writes A 5, B 8 and C 16, and half our `SIZE` in
/// `VS_HALTI5_OUTPUT_COUNT` (the note has both).
pub fn vs_halti5_unk008a0(vs_output_count: u32) -> u32 {
    vs_window_words(vs_output_count).cache_config
}

/// The C query beside `gc_debug_set_vs_out_quarter`: the word a draw with
/// `vs_output_count` outputs is given now, for the A/B run's console. A test
/// knob: only with `test-knobs`.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_vs_halti5_unk008a0(vs_output_count: u32) -> u32 {
    vs_halti5_unk008a0(vs_output_count)
}

/// The `VS_HALTI5_UNK008A0` word: Mesa's, or with `quarter_c` field C at
/// `0x44 / count` (at least 1) from two outputs on ([`vs_halti5_unk008a0`]
/// says which part takes which; the i.MX 8M Nano takes neither).
pub fn unk008a0_word(vs_output_count: u32, quarter_c: bool) -> u32 {
    let n = vs_output_count.max(1);
    let numerator = if quarter_c && n > 1 { 0x44 } else { 0x110 };
    0x0001_000e | ((numerator / n).max(1) << 20)
}

/// The `SH_CONFIG` word: RTNE rounding, as Mesa writes it, on every part and
/// under every lane-z knob mode but one; under mode 5 on the ST row
/// (`knobs_lane_z::LANE_Z_DUAL16_SH_CONFIG`, dual16-study H2) the DUAL16 bit
/// too. Written at the context init and at both stages' code pointers.
pub fn sh_config() -> u32 {
    if super::knobs_lane_z::dual16_sh_config() {
        GC_SH_CONFIG_RTNE_ROUNDING | GC_SH_CONFIG_DUAL16
    } else {
        GC_SH_CONFIG_RTNE_ROUNDING
    }
}

/// The DUAL16 bit of the fragment stage's `PS_INPUT_COUNT`: 0 on every part
/// and under every lane-z knob mode but one, [`GC_PS_INPUT_COUNT_DUAL16`]
/// under mode 5 on the ST row (with [`sh_config`]'s DUAL16).
pub fn ps_input_count_dual16() -> u32 {
    if super::knobs_lane_z::dual16_sh_config() {
        GC_PS_INPUT_COUNT_DUAL16
    } else {
        0
    }
}

/// Point the instruction cache at each stage's code. The whole shader is one
/// range starting at zero; the count register takes the last instruction's
/// index.
///
/// The prefetch that starts the fetch is deliberately NOT here: it belongs
/// after the uniforms ([`emit_prefetch`] says why), and this block has to be
/// the last thing written before them.
pub fn emit_shader_code(c: &mut GcCmd, d: &GcDraw) {
    let (vs_instr, fs_instr) = (d.vs.usc_dw / 4, d.fs.usc_dw / 4);

    c.state(GC_VS_NEWRANGE_LOW, 0);
    c.state(GC_VS_HALTI5_RANGE_HIGH, vs_instr);
    c.state(GC_VS_INST_ADDR, d.vs_code_gpu as u32);
    c.state(GC_SH_CONFIG, sh_config());
    c.state(GC_SH_ICACHE_CONTROL, GC_SH_ICACHE_ENABLE);
    c.state(GC_VS_ICACHE_COUNT, vs_instr.saturating_sub(1));

    c.state(GC_PS_NEWRANGE_LOW, 0);
    c.state(GC_PS_HALTI5_RANGE_HIGH, fs_instr);
    c.state(GC_PS_INST_ADDR, d.fs_code_gpu as u32);
    c.state(GC_SH_CONFIG, sh_config());
    c.state(GC_SH_ICACHE_CONTROL, GC_SH_ICACHE_ENABLE);
    c.state(GC_PS_ICACHE_COUNT, fs_instr.saturating_sub(1));
}

/// The TEXKILL opcode (`isa_tables.rs` `texkill*`, `bits: 0x17`): the low six
/// bits of instruction word 0 plus bit 6, which sits in word 2 bit 16.
const OPCODE_TEXKILL: u32 = 0x17;

/// Does this fragment program hold a TEXKILL (a `discard`)?
///
/// A shader is a whole number of 128-bit instructions, four words each. The
/// opcode is the same bits in every form of the instruction, so the scan needs
/// no decode. Early depth needs the answer (`backend::fs_discards`,
/// docs/notes/gc-tiled-wire.md): a fragment that can be killed must not write
/// depth before the shader has run.
///
/// A trailing partial instruction is ignored.
pub fn discards(words: &[u32]) -> bool {
    words.as_chunks::<4>().0.iter().any(|i| ((i[0] & 0x3f) | (((i[2] >> 16) & 1) << 6)) == OPCODE_TEXKILL)
}

/// [`discards`] of a program, cached by its code address: the scan reads the
/// whole program and a draw asks again for the same program every frame. A
/// fixed table of direct-mapped slots, so it needs no allocator and `ShcViv`
/// (pinned by `src/abi_layout.rs`) gains no field.
///
/// The key is the address the program was uploaded to, so the owner calls
/// [`DiscardCache::forget`] when that memory is freed or reused.
pub struct DiscardCache {
    slots: [Option<(u64, bool)>; Self::SLOTS],
}

impl DiscardCache {
    const SLOTS: usize = 16;

    pub const fn new() -> Self {
        Self { slots: [None; Self::SLOTS] }
    }

    fn slot(code_addr: u64) -> usize {
        // Code is 16-byte aligned (one instruction), so drop those bits.
        ((code_addr >> 4) as usize) % Self::SLOTS
    }

    /// Whether the program at `code_addr` holds a TEXKILL; scans `words` only
    /// when the address is not cached.
    pub fn discards(&mut self, code_addr: u64, words: &[u32]) -> bool {
        let i = Self::slot(code_addr);
        if let Some((a, d)) = self.slots[i] {
            if a == code_addr {
                return d;
            }
        }
        let d = discards(words);
        self.slots[i] = Some((code_addr, d));
        d
    }

    /// Drop the answer for `code_addr`: its memory was freed or reused.
    pub fn forget(&mut self, code_addr: u64) {
        let i = Self::slot(code_addr);
        if matches!(self.slots[i], Some((a, _)) if a == code_addr) {
            self.slots[i] = None;
        }
    }
}

impl Default for DiscardCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Start both stages fetching. This runs after the uniforms, and the order is
/// the whole point.
///
/// The two stages share one constant register file, so something has to say
/// which stage a write into it is meant for. Below HALTI5 the driver says so
/// explicitly in SH_CONTROL; at HALTI5, which this part is, it does not -- the
/// hardware steers each write to whichever stage the shader state written just
/// before it belongs to. Mesa calls that auto-steering and marks the sequence
/// "do not change ordering unless necessary" for exactly this reason.
///
/// So a prefetch between the fragment stage's shader block and its constants
/// breaks the steering: VS_ICACHE_PREFETCH is a vertex-stage register, and
/// after it the file is steered at the vertex stage, so the fragment stage's
/// constants land in the vertex stage's half and its shader reads zeros.
///
/// That is not a reading of somebody's source. The stream Mesa produces for
/// this part was captured on the host against its drm-shim
/// (`tools/vivante/cs_golden.c`, decoded by `cs_decode.py`) and it writes, in
/// this order: both stages' icache blocks, both UNIFORM_BASE registers, the
/// constants, and only then the two prefetches.
///
/// The `[loop]` hang knob's mode 3 leaves both out (a test knob).
pub fn emit_prefetch(c: &mut GcCmd) {
    if !super::knob_loop_hang::prefetch() {
        return;
    }
    c.state(GC_VS_ICACHE_PREFETCH, 0);
    c.state(GC_PS_ICACHE_PREFETCH, 0);
}

/// Resolve one constant register: a literal the compiler folded in, a dword
/// of the stage's uniform block, or a property of a bound texture.
fn const_value(d: &GcDraw, contents: u8, data: u32, block: &[u32], fragment: bool) -> u32 {
    match contents {
        SHC_VIV_CONST_LITERAL => return data,
        /* gl_FragCoord.y' = y * scale + offset (select.rs `frag_coord`): the
         * flip only where this backend draws the target mirrored. */
        crate::shaderc::SHC_VIV_CONST_FRAGCOORD_Y_SCALE => {
            return if super::backend::mirrors(d.gl.flip_y) { (-1.0f32).to_bits() } else { 1.0f32.to_bits() };
        }
        /* an address `load` reads from (select.rs `ubo_addr_reg`): data 0
         * the frame-arena copy of the stage array, data k + 1 block k's
         * range (backend.rs `block_gpu`), per draw */
        crate::shaderc::SHC_VIV_CONST_UBO_ADDR => {
            let (array, blocks) =
                if fragment { (d.fs_ubo_gpu, &d.fs_block_gpu) } else { (d.vs_ubo_gpu, &d.vs_block_gpu) };
            let gpu = match (data as usize).checked_sub(1) {
                None => array,
                Some(k) => blocks.get(k).copied().unwrap_or(0),
            };
            return gpu as u32;
        }
        /* gl_PointCoord.t' = t * scale + offset (select.rs `point_coord`):
         * the flip where this backend does NOT draw the target mirrored */
        crate::shaderc::SHC_VIV_CONST_PNTC_Y_SCALE => {
            return if super::backend::mirrors(d.gl.flip_y) { 1.0f32.to_bits() } else { (-1.0f32).to_bits() };
        }
        crate::shaderc::SHC_VIV_CONST_PNTC_Y_OFFSET => {
            return if super::backend::mirrors(d.gl.flip_y) { 0 } else { 1.0f32.to_bits() };
        }
        crate::shaderc::SHC_VIV_CONST_FRAGCOORD_Y_OFFSET => {
            return if super::backend::mirrors(d.gl.flip_y) { (d.gl.target_h as f32).to_bits() } else { 0 };
        }
        SHC_VIV_CONST_UNIFORM => {
            /* A uniform the shader reads but the block does not reach is NOT a
             * zero uniform, and returning one silently is how a wrong colour
             * looks exactly like a correct black. The fragment-uniform defect
             * (gl_test case 1, measured 2026-09-21) has that shape: every
             * candidate in the upload path has since been eliminated against
             * Mesa's etna_uniforms_write, so a block that never arrived is the
             * next suspect. Give the absence its own representation instead of
             * a value indistinguishable from a real one -- the stage and the
             * two numbers are what name the cause on the first board run. */
            return match block.get(data as usize) {
                Some(v) => *v,
                None => {
                    /* Once: this runs for every constant of every draw, and a
                     * line per draw was 2.7 s of the i.MX8MP cluster's frame
                     * 2 (padding lanes the compiler described as uniform
                     * dwords, tests/gc_const_map.rs). */
                    glog_once!(
                        "yakogl/vivante: {} uniform dword {} missing, block holds {} (reading 0; logged once)",
                        if fragment { "fragment" } else { "vertex" },
                        data,
                        block.len()
                    );
                    0
                }
            };
        }
        _ => {}
    }
    let binds: &[GlesTextureBind] = if fragment { d.textures } else { d.vs_textures };
    let Some(t) = binds.iter().find(|t| t.unit as u32 == data) else {
        return 0;
    };
    /* The size registers are the size of the BASE level: textureSize(s, lod)
     * is the size of level base + lod (ES 3.0.6 8.9.12), and the shader
     * (select.rs `tex_size_at_level`) shifts what it reads here by `lod`
     * only. The bind's width, height and layers stay level 0's, which the
     * descriptor and the level addresses need, so the shift by the base
     * level is made here, as Mesa's etnaviv_uniforms.c does
     * (u_minify(width0, first_level)). A 2D array's layer count is not a
     * level property and is not shifted. */
    let base = u32::from(t.base_level);
    let minify = |v: u32| v.checked_shr(base).unwrap_or(0).max(1);
    let f = match contents {
        SHC_VIV_CONST_TEXTURE_WIDTH => return minify(t.width),
        SHC_VIV_CONST_TEXTURE_HEIGHT => return minify(t.height),
        /* textureSize()'s third component: the layers of an array or the
         * slices of a volume (the volume's shifted to the base level). It
         * was hard-coded to 1 back when every texture reached the backend as
         * one flat 2D image and the count was not in the bind; it is now. A
         * cube reports 1, which is what GL says textureSize(samplerCube)
         * returns -- it has no third component. */
        SHC_VIV_CONST_TEXTURE_DEPTH => {
            return match t.type_ {
                GLES_TEXTYPE_2D_ARRAY => t.layers.max(1) as u32,
                GLES_TEXTYPE_3D => minify(t.layers.max(1) as u32),
                _ => 1,
            }
        }
        SHC_VIV_CONST_TEXRECT_SCALE_X => {
            if t.width != 0 {
                1.0 / t.width as f32
            } else {
                0.0
            }
        }
        SHC_VIV_CONST_TEXRECT_SCALE_Y => {
            if t.height != 0 {
                1.0 / t.height as f32
            } else {
                0.0
            }
        }
        SHC_VIV_CONST_SAMPLER_LOD_MAX if t.mip_filter != 0 && t.mip_levels != 0 => (t.mip_levels - 1) as f32,
        /* SHC_VIV_CONST_SAMPLER_LOD_MIN, _LOD_BIAS and anything else */
        _ => 0.0,
    };
    f.to_bits()
}

/// Dwords per LOAD_STATE of the constant file. The header's count field is
/// ten bits (Mesa cmdstream.xml.h VIV_FE_LOAD_STATE_HEADER_COUNT__MASK
/// 0x03ff0000), so one command can never carry the 1,100 dwords of a vertex
/// shader with 275 registers; a count of 1024 would even set the FIXP bit
/// above it. 256 keeps each piece well inside it and the buffer small.
const UNIFORM_CHUNK: usize = 256;

/// Write the first `room` dwords of one stage's constant file at `base`: its
/// share of the file the two stages hold together. The link refuses a
/// program whose two files do not fit ([`constant_files_fit`]), so `room`
/// cuts nothing off a linked program.
fn emit_stage_uniforms(
    c: &mut GcCmd,
    d: &GcDraw,
    sh: &ShcShader,
    base: u32,
    room: usize,
    block: &[u32],
    fragment: bool,
) {
    let contents = sh.viv.const_contents();
    let data = sh.viv.const_data();
    let n = contents.len().min(data.len()).min(room);

    let mut values = [0u32; UNIFORM_CHUNK];
    let mut first = 0;
    while first < n {
        let len = (n - first).min(UNIFORM_CHUNK);
        for (k, v) in values[..len].iter_mut().enumerate() {
            *v = const_value(d, contents[first + k], data[first + k], block, fragment);
        }
        c.state_multi(base + 4 * first as u32, &values[..len]);
        first += len;
    }
}

pub use yakogl_core::gpu::vivante::constant_registers;

pub use yakogl_core::gpu::vivante::constant_files_fit;
/* the file the link checks against (yakogl-core's) is the one this back end
 * programs */
const _: () = assert!(GC_NUM_CONSTANTS == yakogl_core::gpu::vivante::GC_NUM_CONSTANTS);

pub fn emit_uniforms(c: &mut GcCmd, d: &GcDraw) {
    /*
     * The two stages share one constant register file: the vertex stage
     * starts at register 0 and the fragment stage after it.
     *
     * The fragment stage's start is a REGISTER number and a register is a
     * vec4, so the vertex stage's dword count is rounded up to a whole one.
     * Mesa divides its own count by four without rounding because its count
     * is already a vec4 multiple; ours is a raw dword count out of the
     * offline table, and a vertex shader with six dwords of constants would
     * truncate to one register and leave the fragment stage's window two
     * dwords under its values.
     */
    let vs_vec4 = constant_registers(d.vs);
    let vs_room = GC_MAX_UNIFORM_DWORDS;
    let fs_room = GC_MAX_UNIFORM_DWORDS.saturating_sub(vs_vec4 as usize * 4);

    c.state(GC_VS_UNIFORM_BASE, 0);
    c.state(GC_PS_UNIFORM_BASE, vs_vec4);
    emit_stage_uniforms(c, d, d.vs, GC_SH_HALTI5_UNIFORMS_VS, vs_room, d.vs_uniforms, false);
    /*
     * A fragment uniform does not reach its shader on this part (measured
     * 2026-09-21: gl_test case 1 fails, and a vertex uniform in the same draw
     * arrives correctly). It is NOT this window address: writing the fragment
     * stage's values through the vertex stage's window instead, at the offset
     * PS_UNIFORM_BASE names, was tried on silicon and case 1 still failed.
     * Everything else here matches Mesa's etna_uniforms_write() -- the
     * table's mapping, both base registers, the ordering against the shader
     * load, the LOAD_STATE encoding.
     */
    emit_stage_uniforms(c, d, d.fs, GC_SH_HALTI5_UNIFORMS_PS + vs_vec4 * 16, fs_room, d.fs_uniforms, true);
}

#[cfg(test)]
mod temp_limit_tests {
    use super::*;

    /// The numbers from the shader that hung the GPU on 2026-09-22, and the
    /// numbers that did not, so this test fails if the limit ever silently
    /// moves.
    ///
    /// dEQP `shaders.algorithm.hsl_to_rgb_*` compiled by our online back end:
    /// the vertex shader wanted 67 temporaries and the fragment shader 68.
    /// This part has 64 (`register_max` in the hwdb row `gc7000UL_6200`) and
    /// `NUM_TEMPS` is six bits, so 67 was programmed as `67 & 0x3f` = **3**.
    /// The hardware reserved three registers per thread and the shader wrote
    /// sixty-seven.
    ///
    /// The same source compiled by the reference back end wants 10, which is
    /// why the reference pair never hung.
    #[test]
    fn the_counts_that_hung_the_gpu_are_refused() {
        assert!(!check_temp_limits_for_test(67, 68), "67 and 68 must be refused");
        assert!(!check_temp_limits_for_test(64, 10), "64 is one past the file and must be refused");
        assert!(check_temp_limits_for_test(63, 63), "63 is the largest expressible count");
        assert!(check_temp_limits_for_test(28, 29), "the pair that did not wrap still draws");
        assert!(check_temp_limits_for_test(10, 10), "the reference back end's counts");
    }

    /// The wrap this refusal replaces, stated as arithmetic so the reason
    /// cannot be lost: every refused value maps onto a *plausible* small one.
    #[test]
    fn the_old_behaviour_turned_too_many_registers_into_too_few() {
        for (asked, wrapped) in [(67u32, 3u32), (68, 4), (64, 0)] {
            assert_eq!(temp_register_num(asked), wrapped);
            assert!(asked > GC_MAX_TEMPS, "{asked} should be refused now");
        }
        // And the value 64 is the worst of them: it wraps to zero, telling the
        // hardware the shader uses no temporaries at all.
        assert_eq!(temp_register_num(64), 0);
    }

    fn check_temp_limits_for_test(vs: u32, fs: u32) -> bool {
        vs <= GC_MAX_TEMPS && fs <= GC_MAX_TEMPS
    }
}

#[cfg(test)]
mod unk008a0_tests {
    use super::*;

    /// The words for every output count a draw can have (the position, up
    /// to 15 varyings, the point size): field C at a quarter of Mesa's from
    /// two outputs on, and Mesa's word.
    const WORDS: [(u32, u32, u32); 17] = [
        /* (outputs, quarter C, Mesa's) */
        (1, 0x1101_000e, 0x1101_000e), /* one output: Mesa's either way */
        (2, 0x0221_000e, 0x0881_000e),
        (3, 0x0161_000e, 0x05a1_000e),
        (4, 0x0111_000e, 0x0441_000e),
        (5, 0x00d1_000e, 0x0361_000e),
        (6, 0x00b1_000e, 0x02d1_000e),
        (7, 0x0091_000e, 0x0261_000e),
        (8, 0x0081_000e, 0x0221_000e), /* the case 262 arm with 7 varyings */
        (9, 0x0071_000e, 0x01e1_000e),
        (10, 0x0061_000e, 0x01b1_000e),
        (11, 0x0061_000e, 0x0181_000e),
        (12, 0x0051_000e, 0x0161_000e),
        (13, 0x0051_000e, 0x0141_000e),
        (14, 0x0041_000e, 0x0131_000e),
        (15, 0x0041_000e, 0x0121_000e),
        (16, 0x0041_000e, 0x0111_000e), /* gl_test case 97, 15 varyings */
        (17, 0x0041_000e, 0x0101_000e), /* 15 varyings and the point size */
    ];

    /// Both words for each output count; Mesa's is `etnaviv_emit.c:140`'s
    /// formula.
    #[test]
    fn the_word_for_each_output_count() {
        for (count, quarter, mesa) in WORDS {
            assert_eq!(unk008a0_word(count, true), quarter, "{count} outputs, quarter C");
            assert_eq!(unk008a0_word(count, false), mesa, "{count} outputs, Mesa's");
            assert_eq!(mesa, 0x0001_000e | ((0x110 / count) << 20), "{count} outputs: Mesa's formula");
        }
    }

    /// The built part's word: the quarter on the i.MX8MP's GC7000UL, Mesa's on
    /// the STM32MP257F (`vivante-st`), and NXP's on the i.MX 8M Nano
    /// (`vivante-imx8mn`). The yakogl-vivante `--lib` rows run this with and
    /// without `vivante-st` (src/vivante/check.rows).
    #[test]
    fn the_built_part_takes_its_word() {
        for (count, quarter, mesa) in WORDS {
            let want = if cfg!(feature = "vivante-st") { mesa } else { quarter };
            if !cfg!(feature = "vivante-imx8mn") {
                assert_eq!(vs_halti5_unk008a0(count), want, "{count} outputs");
                assert_eq!(vs_window_words(count).output_count, count | (count * 0x10) << 8, "{count} outputs");
            }
        }
        if cfg!(feature = "vivante-imx8mn") {
            for (count, output_count, unk008a0) in [
                (1, 0x0801, 0x0100_8005),
                (2, 0x1002, 0x0100_8005),
                (3, 0x1803, 0x00f0_8005),
                (8, 0x4008, 0x0050_8005),
                (10, 0x500a, 0x0030_8005),
                (15, 0x780f, 0x0030_8005),
            ] {
                assert_eq!(vs_window_words(count).output_count, output_count, "{count} outputs");
                assert_eq!(vs_halti5_unk008a0(count), unk008a0, "{count} outputs");
            }
        }
    }

    /// Fields A and B are Mesa's in every word, and C never reaches 0 or
    /// leaves its nine bits (VIVS_VS_HALTI5_UNK008A0_C__MASK 0x1ff00000).
    #[test]
    fn fields_a_and_b_are_mesas_and_c_stays_in_range() {
        for quarter_c in [false, true] {
            for count in 0..=17 {
                let w = unk008a0_word(count, quarter_c);
                assert_eq!(w & 0x000f_ffff, 0x0001_000e, "{count}: A and B");
                assert!((1..=0x1ff).contains(&(w >> 20)), "{count}: C {}", w >> 20);
                assert_eq!(w & !0x1fff_ffff, 0, "{count}: bits above C");
            }
        }
    }
}
