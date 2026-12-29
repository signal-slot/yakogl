// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A shader bundle: one program's bytes for the arch-7 Mali and the facts of
//! Mesa's `pan_shader_info` (src/panfrost/compiler/pan_compiler.h:426-560)
//! that `pf_tri`'s descriptors are built from. The compiler is host-side:
//! yakogl's arch-7 compile writes a bundle from GLSL
//! (src/shaderc/online/mali/snir/bifrost_tri_tests.rs, the files of
//! `tri/*.bundle`), and `pf_tri --shaders FILE` draws with it. [`Bundle::mesa_tri`]
//! is the same program as Mesa compiled it (tri_shaders.rs), the default.
//!
//! # Format (version 1)
//!
//! Text, one fact per line: a key, then its values separated by blanks.
//! Lines starting with `#` and empty lines are comments (a bundle starts
//! with its SPDX lines). The first other line is
//! `yakogl-mali-shader-bundle 1`, the last `end`; every key below is
//! present once except the repeated `vs.varying`, `fs.varying`,
//! `fs.message` and `fs.blend`. Numbers are decimal or `0x` hex; a type is a
//! `nir_alu_type` as base and size (`float32`, `float16`, `int32`,
//! `uint32`).
//!
//! | key | values | Mesa's field |
//! | --- | --- | --- |
//! | `name` | the program's name; `pf_tri` picks its expected picture by it | |
//! | `gpu_id` | the GPU it was compiled for | `inputs->gpu_id` |
//! | `vs.code` | hex: the position program, then the varying one | the binary |
//! | `vs.work_reg_count`, `vs.preload` | registers; bit r: r is preloaded | `work_reg_count`, `preload` |
//! | `vs.secondary_enable`, `vs.secondary_offset` | 0/1; the varying program's offset in `vs.code` | `vs.secondary_enable`, `vs.secondary_offset` |
//! | `vs.secondary_work_reg_count`, `vs.secondary_preload` | as above, of the varying program | `vs.secondary_*` |
//! | `vs.tls_size`, `fs.tls_size` | bytes of thread storage | `tls_size` |
//! | `vs.fau`, `fs.fau` | each pushed 32-bit word as `ubo:byte offset` | `fau` (`pan_fau_layout`) |
//! | `vs.sysvals`, `fs.sysvals` | the sysval of each vec4 of UBO 1: `viewport_scale`, `viewport_offset`, `blend_constants` | `panfrost_compiled_shader::sysvals` |
//! | `vs.ubo_count`, `fs.ubo_count` | uniform buffers | `ubo_count` |
//! | `vs.attributes` | the GLSL attribute of each attribute record | `attribute_count`, the records' order |
//! | `vs.varying K ...` | slot K of the vertex varying layout: `position`, `none`, or `generic LOCATION TYPE NCOMPS OFFSET` | `varyings.formats` (`pan_varying_slot`) |
//! | `vs.generic_size` | bytes per vertex of the generic varyings | `varyings.formats.generic_size_B` |
//! | `fs.code`, `fs.work_reg_count`, `fs.preload` | as for the vertex shader | |
//! | `fs.varying K LOCATION TYPE` | slot K the fragment shader loads | `varyings.formats` |
//! | `fs.message K ...` | message preload K: `disabled`, `ld_var INDEX f16/f32 NCOMPS`, `var_tex INDEX TEXTURE f16/f32 SKIP ZERO_LOD` | `bifrost.messages[K]` |
//! | `fs.wait` | `wait_6 wait_7` as 0/1 | `bifrost.wait_6`, `wait_7` |
//! | `fs.outputs_written` | bit mask of `FRAG_RESULT_*` | `outputs_written` |
//! | `fs.flags` | `writes_depth= writes_stencil= writes_coverage= can_discard= writes_global= sample_shading= outputs_read=` | `fs.*`, `writes_global` |
//! | `fs.blend RT TYPE` | the type render target RT's `BLEND` takes | `bifrost.blend[RT].type` |
//!
//! A bundle holds no texture, sampler or user uniform: the compile refuses
//! a program that has one, as `pf_tri`'s frame has no descriptor for them;
//! `texture_count`, `sampler_count`, `contains_barrier` and
//! `fs.early_fragment_tests` are 0.

use crate::tri_shaders;

/// The first line of a bundle.
pub const MAGIC: &str = "yakogl-mali-shader-bundle 1";

/// A `nir_alu_type`: the base type and the bit size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AluType {
    pub base: Base,
    pub bits: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Float,
    Int,
    Uint,
    Bool,
}

impl AluType {
    pub const FLOAT16: AluType = AluType { base: Base::Float, bits: 16 };
    pub const FLOAT32: AluType = AluType { base: Base::Float, bits: 32 };

    fn parse(s: &str) -> Result<AluType, String> {
        let (base, bits) = if let Some(b) = s.strip_prefix("float") {
            (Base::Float, b)
        } else if let Some(b) = s.strip_prefix("uint") {
            (Base::Uint, b)
        } else if let Some(b) = s.strip_prefix("int") {
            (Base::Int, b)
        } else if let Some(b) = s.strip_prefix("bool") {
            (Base::Bool, b)
        } else {
            return Err(format!("the type {s}"));
        };
        Ok(AluType { base, bits: bits.parse().map_err(|_| format!("the type {s}"))? })
    }
}

/// A sysval of UBO 1 (`PAN_SYSVAL_*`, src/gallium/drivers/panfrost/
/// pan_context.h:291-305).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sysval {
    ViewportScale,
    ViewportOffset,
    BlendConstants,
}

/// A slot of the vertex shader's varying layout (`struct pan_varying_slot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VsVarying {
    /// An empty slot.
    None,
    /// `VARYING_SLOT_POS`, the position buffer.
    Position,
    /// A generic varying in the general buffer.
    Generic { location: u8, ty: AluType, ncomps: u8, offset: u32 },
}

/// A message the fragment shader preloads (`struct bifrost_message_preload`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Disabled,
    LdVar { index: u32, fp16: bool, ncomps: u32 },
    VarTex { index: u32, texture: u32, fp16: bool, skip: bool, zero_lod: bool },
}

/// The fragment shader's flags of `pan_shader_update_info`
/// (pan_compiler.c:242-289) and `writes_global` (:302).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FsFlags {
    pub writes_depth: bool,
    pub writes_stencil: bool,
    pub writes_coverage: bool,
    pub can_discard: bool,
    pub writes_global: bool,
    pub sample_shading: bool,
    pub outputs_read: u32,
}

impl FsFlags {
    /// `info->fs.can_fpk` (pan_compiler.c:269-271).
    pub fn can_fpk(&self) -> bool {
        !self.writes_depth
            && !self.writes_stencil
            && !self.writes_coverage
            && !self.can_discard
            && self.outputs_read == 0
    }
}

/// What both stages carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage {
    pub code: Vec<u8>,
    pub work_reg_count: u32,
    pub preload: u64,
    pub tls_size: u32,
    /// Each pushed word: (UBO, byte offset).
    pub fau: Vec<(u32, u32)>,
    pub sysvals: Vec<Sysval>,
    pub ubo_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vertex {
    pub stage: Stage,
    pub secondary_enable: bool,
    pub secondary_offset: u32,
    pub secondary_work_reg_count: u32,
    pub secondary_preload: u64,
    pub attributes: Vec<String>,
    pub varyings: Vec<VsVarying>,
    pub generic_size: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fragment {
    pub stage: Stage,
    /// Each slot the shader loads: (location, type).
    pub varyings: Vec<(u8, AluType)>,
    pub messages: [Message; 2],
    pub wait_6: bool,
    pub wait_7: bool,
    pub outputs_written: u64,
    pub flags: FsFlags,
    /// (render target, type) of each target the program blends to.
    pub blend: Vec<(u32, AluType)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub name: String,
    pub gpu_id: u32,
    pub vs: Vertex,
    pub fs: Fragment,
}

fn num<T: TryFrom<u64>>(s: &str) -> Result<T, String> {
    let v = match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16),
        None => s.parse(),
    }
    .map_err(|_| format!("not a number: {s}"))?;
    T::try_from(v).map_err(|_| format!("out of range: {s}"))
}

fn flag(s: &str) -> Result<bool, String> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(format!("not 0 or 1: {s}")),
    }
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("code is not hex bytes".into());
    }
    Ok((0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex")).collect())
}

fn fau(vals: &[&str]) -> Result<Vec<(u32, u32)>, String> {
    vals.iter()
        .map(|w| {
            let (u, o) = w.split_once(':').ok_or_else(|| format!("a FAU word is ubo:offset, not {w}"))?;
            Ok((num(u)?, num(o)?))
        })
        .collect()
}

fn sysvals(vals: &[&str]) -> Result<Vec<Sysval>, String> {
    vals.iter()
        .map(|s| match *s {
            "viewport_scale" => Ok(Sysval::ViewportScale),
            "viewport_offset" => Ok(Sysval::ViewportOffset),
            "blend_constants" => Ok(Sysval::BlendConstants),
            _ => Err(format!("the sysval {s}")),
        })
        .collect()
}

fn fp16(s: &str) -> Result<bool, String> {
    match s {
        "f16" => Ok(true),
        "f32" => Ok(false),
        _ => Err(format!("a register format is f16 or f32, not {s}")),
    }
}

/// The values of a repeated key, by index, all present.
fn indexed<T: Clone>(items: Vec<(usize, T)>, what: &str) -> Result<Vec<T>, String> {
    let n = items.iter().map(|i| i.0 + 1).max().unwrap_or(0);
    let mut out: Vec<Option<T>> = vec![None; n];
    for (k, v) in items {
        if out[k].replace(v).is_some() {
            return Err(format!("{what} {k} twice"));
        }
    }
    out.into_iter().enumerate().map(|(k, v)| v.ok_or_else(|| format!("no {what} {k}"))).collect()
}

impl Bundle {
    /// A bundle from its text (the format above).
    pub fn parse(text: &str) -> Result<Bundle, String> {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
        if lines.next() != Some(MAGIC) {
            return Err(format!("the first line after the comments is not `{MAGIC}`"));
        }
        let mut kv: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
        let (mut vs_vary, mut fs_vary, mut msgs, mut blend) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut ended = false;
        for l in lines {
            if ended {
                return Err("a line after `end`".into());
            }
            let mut w = l.split_whitespace();
            let key = w.next().unwrap_or("");
            let vals: Vec<&str> = w.collect();
            let at = |vals: &[&str]| -> Result<usize, String> { num(vals.first().ok_or(format!("{key}: no index"))?) };
            match key {
                "end" => ended = true,
                "vs.varying" => {
                    let k = at(&vals)?;
                    let v = match vals.get(1..) {
                        Some(["none"]) => VsVarying::None,
                        Some(["position"]) => VsVarying::Position,
                        Some(["generic", loc, ty, n, off]) => VsVarying::Generic {
                            location: num(loc)?,
                            ty: AluType::parse(ty)?,
                            ncomps: num(n)?,
                            offset: num(off)?,
                        },
                        _ => return Err(format!("vs.varying: {l}")),
                    };
                    vs_vary.push((k, v));
                }
                "fs.varying" => {
                    let [k, loc, ty] = vals[..] else { return Err(format!("fs.varying: {l}")) };
                    fs_vary.push((num(k)?, (num(loc)?, AluType::parse(ty)?)));
                }
                "fs.message" => {
                    let k = at(&vals)?;
                    let m = match vals.get(1..) {
                        Some(["disabled"]) => Message::Disabled,
                        Some(["ld_var", i, f, n]) => Message::LdVar { index: num(i)?, fp16: fp16(f)?, ncomps: num(n)? },
                        Some(["var_tex", i, t, f, s, z]) => Message::VarTex {
                            index: num(i)?,
                            texture: num(t)?,
                            fp16: fp16(f)?,
                            skip: flag(s)?,
                            zero_lod: flag(z)?,
                        },
                        _ => return Err(format!("fs.message: {l}")),
                    };
                    msgs.push((k, m));
                }
                "fs.blend" => {
                    let [rt, ty] = vals[..] else { return Err(format!("fs.blend: {l}")) };
                    blend.push((num(rt)?, AluType::parse(ty)?));
                }
                _ => {
                    if kv.insert(key, vals).is_some() {
                        return Err(format!("{key} twice"));
                    }
                }
            }
        }
        if !ended {
            return Err("no `end` line: the bundle is cut short".into());
        }
        type Kv<'a> = std::collections::BTreeMap<&'a str, Vec<&'a str>>;
        fn take<'a>(kv: &mut Kv<'a>, k: &str) -> Result<Vec<&'a str>, String> {
            kv.remove(k).ok_or_else(|| format!("no {k}"))
        }
        fn one(kv: &mut Kv<'_>, k: &str) -> Result<String, String> {
            match take(kv, k)?[..] {
                [v] => Ok(v.to_string()),
                _ => Err(format!("{k}: one value")),
            }
        }
        let kv = &mut kv;
        let name = one(kv, "name")?;
        let gpu_id = num(&one(kv, "gpu_id")?)?;
        let stage = |kv: &mut Kv<'_>, p: &str| -> Result<Stage, String> {
            Ok(Stage {
                code: unhex(&one(kv, &format!("{p}.code"))?)?,
                work_reg_count: num(&one(kv, &format!("{p}.work_reg_count"))?)?,
                preload: num(&one(kv, &format!("{p}.preload"))?)?,
                tls_size: num(&one(kv, &format!("{p}.tls_size"))?)?,
                fau: fau(&take(kv, &format!("{p}.fau"))?)?,
                sysvals: sysvals(&take(kv, &format!("{p}.sysvals"))?)?,
                ubo_count: num(&one(kv, &format!("{p}.ubo_count"))?)?,
            })
        };
        let vs_stage = stage(kv, "vs")?;
        let fs_stage = stage(kv, "fs")?;
        let vs = Vertex {
            stage: vs_stage,
            secondary_enable: flag(&one(kv, "vs.secondary_enable")?)?,
            secondary_offset: num(&one(kv, "vs.secondary_offset")?)?,
            secondary_work_reg_count: num(&one(kv, "vs.secondary_work_reg_count")?)?,
            secondary_preload: num(&one(kv, "vs.secondary_preload")?)?,
            attributes: take(kv, "vs.attributes")?.iter().map(|s| s.to_string()).collect(),
            varyings: indexed(vs_vary, "vs.varying")?,
            generic_size: num(&one(kv, "vs.generic_size")?)?,
        };
        let [w6, w7] = take(kv, "fs.wait")?[..] else { return Err("fs.wait: two values".into()) };
        let mut flags = FsFlags::default();
        for f in take(kv, "fs.flags")? {
            let (k, v) = f.split_once('=').ok_or_else(|| format!("fs.flags: {f}"))?;
            match k {
                "writes_depth" => flags.writes_depth = flag(v)?,
                "writes_stencil" => flags.writes_stencil = flag(v)?,
                "writes_coverage" => flags.writes_coverage = flag(v)?,
                "can_discard" => flags.can_discard = flag(v)?,
                "writes_global" => flags.writes_global = flag(v)?,
                "sample_shading" => flags.sample_shading = flag(v)?,
                "outputs_read" => flags.outputs_read = num(v)?,
                _ => return Err(format!("fs.flags: {k}")),
            }
        }
        let msgs = indexed(msgs, "fs.message")?;
        let [m0, m1] = msgs[..] else { return Err("fs.message: two of them".into()) };
        let fs = Fragment {
            stage: fs_stage,
            varyings: indexed(fs_vary, "fs.varying")?,
            messages: [m0, m1],
            wait_6: flag(w6)?,
            wait_7: flag(w7)?,
            outputs_written: num(&one(kv, "fs.outputs_written")?)?,
            flags,
            blend,
        };
        if let Some(k) = kv.keys().next() {
            return Err(format!("unknown key {k}"));
        }
        if vs.secondary_offset as usize > vs.stage.code.len() {
            return Err("vs.secondary_offset past vs.code".into());
        }
        Ok(Bundle { name, gpu_id, vs, fs })
    }

    /// `pf_tri.{vert,frag}` as Mesa 26.2.1 compiled it for the G31: the
    /// programs of tri_shaders.rs, packed as Mesa packs them (the position
    /// program and the varying one in one binary, each padded for the
    /// prefetcher: the varying one at +0xc0, the binary 0x160 bytes, as the
    /// drm-shim trace's "code size" says), and the shader facts that trace
    /// shows: its Renderer State descriptors (tri_mesa_consts.rs `VS_RSD`,
    /// `FS_RSD`: 32 registers per thread, the preloads, the message preload
    /// and wait dependency, two attributes, varying counts, two uniform
    /// buffers, three and two FAU slots), its blend descriptor (F16), its
    /// varying records and buffers (v_col RGBA32F at offset 0, 16 bytes a
    /// vertex) and its push uniforms (the viewport's scale and offset words,
    /// the four blend constant words). Mesa's `work_reg_count` is 32 (`bi_ra.c`
    /// gives 32 or 64, the trace's "2 threads" and "32 Per Thread" say 32);
    /// its preload masks are the registers its descriptors name (r58, r59,
    /// r61, r62; r61, r62; coverage, r60, and the r0-r1 the LD_VAR preload
    /// fills).
    pub fn mesa_tri() -> Bundle {
        let mut vs_code = tri_shaders::VS_POSITION.to_vec();
        vs_code.resize(tri_shaders::VS_VARYING_OFFSET as usize, 0);
        vs_code.extend_from_slice(&tri_shaders::VS_VARYING);
        vs_code.resize(tri_shaders::VS_BINARY_BYTES, 0);
        let mut fs_code = tri_shaders::FS.to_vec();
        fs_code.resize(tri_shaders::FS_BINARY_BYTES, 0);
        let vs_push = vec![(1, 0), (1, 16), (1, 4), (1, 20), (1, 8), (1, 24)];
        Bundle {
            name: "pf_tri".into(),
            gpu_id: 0x7093_0000,
            vs: Vertex {
                stage: Stage {
                    code: vs_code,
                    work_reg_count: 32,
                    preload: (1 << 58) | (1 << 59) | (1 << 61) | (1 << 62),
                    tls_size: 0,
                    fau: vs_push,
                    sysvals: vec![Sysval::ViewportScale, Sysval::ViewportOffset],
                    ubo_count: 2,
                },
                secondary_enable: true,
                secondary_offset: tri_shaders::VS_VARYING_OFFSET as u32,
                secondary_work_reg_count: 32,
                secondary_preload: (1 << 61) | (1 << 62),
                attributes: vec!["pos".into(), "col".into()],
                varyings: vec![
                    VsVarying::Position,
                    VsVarying::Generic { location: 32, ty: AluType::FLOAT32, ncomps: 4, offset: 0 },
                ],
                generic_size: 16,
            },
            fs: Fragment {
                stage: Stage {
                    code: fs_code,
                    work_reg_count: 32,
                    preload: (1 << 60) | 0b11,
                    tls_size: 0,
                    fau: vec![(1, 0), (1, 4), (1, 8), (1, 12)],
                    sysvals: vec![Sysval::BlendConstants],
                    ubo_count: 2,
                },
                varyings: vec![(32, AluType::FLOAT16)],
                messages: [Message::LdVar { index: 0, fp16: true, ncomps: 4 }, Message::Disabled],
                wait_6: true,
                wait_7: false,
                outputs_written: 0xff0,
                flags: FsFlags::default(),
                blend: vec![(0, AluType::FLOAT16)],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PF_TRI: &str = include_str!("../tri/pf_tri.bundle");
    const PF_MIX: &str = include_str!("../tri/pf_mix.bundle");

    #[test]
    fn the_committed_bundles_parse() {
        for t in [PF_TRI, PF_MIX] {
            let b = Bundle::parse(t).unwrap();
            assert_eq!(b.gpu_id, 0x7093_0000);
        }
    }

    /// The compiler's bundle of pf_tri is Mesa's program, field for field:
    /// the same bytes and every fact the descriptors are built from.
    #[test]
    fn the_compiler_s_pf_tri_is_mesa_s() {
        assert_eq!(Bundle::parse(PF_TRI).unwrap(), Bundle::mesa_tri());
    }

    #[test]
    fn a_damaged_bundle_is_refused() {
        let cut = &PF_TRI[..PF_TRI.find("\nend").unwrap()];
        assert!(Bundle::parse(cut).unwrap_err().contains("end"));
        let odd = PF_TRI.replacen("vs.work_reg_count 32", "vs.work_reg_count 32 1", 1);
        assert!(Bundle::parse(&odd).is_err());
        let unknown = PF_TRI.replacen("\nend", "\nvs.extra 1\nend", 1);
        assert!(Bundle::parse(&unknown).unwrap_err().contains("unknown key"));
        assert!(Bundle::parse(&PF_TRI.replacen("bundle 1", "bundle 2", 1)).is_err());
    }
}
