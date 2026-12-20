// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `yakogl-precompile --describe VS FS [-D NAME[=VALUE]]...` (GC7000 only):
//! compile and link one program with the product's own compiler, as the GL
//! core does (`drive`), and print what a draw with it tells the hardware.
//!
//! It is for shaders that cannot be committed (an application's): run it on
//! the host, read the counts, and compare them with what is pinned for the
//! committed programs. The counts come from the code the driver programs
//! them with, not from a copy of it: `vivante::shader::VaryingLink` (the
//! varying rows and every count of them `emit_shader_state` writes),
//! `vivante::shader::pa_attribute_rows`, and `shaderc::online::abi` (the
//! vertex shader's output rows and the temporaries bound its compile
//! applied).
//!
//! The report assumes a single-sample draw (no gc_debug_msaa extras). The
//! vertex temporaries a draw programs can exceed the shader's own count by
//! the vertex elements it binds; the report prints the shader's count.

use crate::drive;
use yakogl::shaderc::online::abi;
use yakogl::shaderc::{
    viv_in_name, viv_lane, viv_rows, ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX, SHC_VIV_NO_REG,
};
use yakogl::vivante::shader::{pa_attribute_rows, VaryingLink, GC_MAX_TEMPS};

/// The exit status of a program the compiler refused (the report says why).
pub const REFUSED: i32 = 3;

/// `-D NAME[=VALUE]` as a `#define` line: `NAME` alone defines it as 1, as a
/// C compiler's `-D` does.
pub fn define_line(arg: &str) -> Result<String, String> {
    let (name, value) = arg.split_once('=').unwrap_or((arg, "1"));
    let ok = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !ok {
        return Err(format!("-D {arg}: not a macro name"));
    }
    Ok(format!("#define {name} {value}"))
}

/// `text` with `defines` (whole `#define` lines) after its `#version` line,
/// which GLSL ES wants first; at the top when it has none.
pub fn with_defines(text: &str, defines: &[String]) -> String {
    if defines.is_empty() {
        return text.to_string();
    }
    let block: String = defines.iter().map(|d| format!("{d}\n")).collect();
    /* the #version line is the first line that is not blank */
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with("#version") {
            return format!("{}{}{block}{}", &text[..at], line, &text[at + line.len()..]);
        }
        if !t.is_empty() {
            break;
        }
        at += line.len();
    }
    format!("{block}{text}")
}

/// The GC7000's instructions in a compiled shader: four words each.
fn instructions(sh: &ShcShader) -> u32 {
    sh.usc_dw / 4
}

/// A fragment input's interpolation, as `ShcVivIo::interp` codes it.
fn interp_name(code: u8) -> &'static str {
    match code {
        0 => "smooth",
        1 => "noperspective",
        2 => "flat",
        _ => "?",
    }
}

/// The report of the program `vs_text` + `fs_text`, and whether the compiler
/// accepted it (false: the report's last line is the refusal, verbatim).
pub fn describe(vs_text: &str, fs_text: &str) -> (String, bool) {
    let mut out = Vec::new();
    let mut h = drive::Holders::default();
    let accepted = report(&mut h, vs_text, fs_text, &mut out);
    if let Err(e) = h.release_all() {
        out.push(format!("error: {e}"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    (text, accepted)
}

fn report(h: &mut drive::Holders, vs_text: &str, fs_text: &str, out: &mut Vec<String>) -> bool {
    /* the GL's order: each shader object compiled, then the link */
    let fs = match drive::compile(h, SHC_STAGE_FRAGMENT, fs_text) {
        Ok(s) => s,
        Err(e) => {
            out.push(format!("refused: fs compile: {e}"));
            return false;
        }
    };
    let vs = match drive::compile(h, SHC_STAGE_VERTEX, vs_text) {
        Ok(s) => s,
        Err(e) => {
            /* the ABI check (abi.rs, vs_load_balancing) refuses at the
             * vertex shader's compile, with the text the compile logs */
            if let Some(at) = e.find("Abi(") {
                out.push(format!("vs: abi check: refused: {}", &e[at..]));
            }
            out.push(format!("refused: vs compile: {e}"));
            return false;
        }
    };
    let (lvs, lfs, link) = match drive::link(h, vs_text, &vs, &fs) {
        Ok(l) => l,
        Err(e) => {
            out.push(format!("refused: link: {e}"));
            return false;
        }
    };

    /* the vertex shader the program draws with (laid out by the link when
     * its compile left the attribute layout to it) */
    let v = &lvs.viv;
    let rows_out = abi::output_rows(v.outputs());
    let ceiling = abi::vs_temps_ceiling(rows_out);
    out.push(format!("vs: instructions {}", instructions(&lvs)));
    out.push(format!("vs: temps {}", lvs.temps));
    out.push(format!("vs: num_out {rows_out} (output rows; {} varying outputs)", v.outputs().len()));
    out.push(format!("vs: vs_load_balancing 0x{:08x}", v.vs_load_balancing));
    /* a compile the check refused did not get here (refused: vs compile) */
    out.push(format!(
        "vs: abi check: accepted (temps {} <= {ceiling}, the bound for {rows_out} output rows)",
        lvs.temps
    ));

    let f = &lfs.viv;
    out.push(format!("fs: instructions {}", instructions(&lfs)));
    out.push(format!("fs: temps {}", lfs.temps));
    out.push(format!(
        "fs: inputs {} in {} rows (recompiled at link: {})",
        f.inputs().iter().filter(|e| !e.is_pad()).count(),
        viv_rows(f.inputs()).count(),
        if link.linked_fs != link.fs { "yes" } else { "no" }
    ));

    /* what emit_shader_state programs from the pair, single-sample */
    let l = VaryingLink::of(v, &lfs);
    let ps_temps = l.ps_temps(lfs.temps, 0);
    out.push(format!("link: varying rows {}", l.varyings));
    out.push(format!("link: VS_OUTPUT_COUNT {}", l.vs_output_count));
    out.push(format!("link: PA_VS_OUTPUT_COUNT {}", l.vs_output_count));
    out.push(format!("link: VS_HALTI5_OUTPUT_COUNT 0x{:08x}", l.vs_halti5_output_count()));
    out.push(format!("link: PS_INPUT_COUNT {}", l.ps_input_count(0)));
    out.push(format!("link: PS temp register count {ps_temps} (max(fs temps {}, rows {} + 1))", lfs.temps, l.varyings));
    out.push(format!("link: PA_ATTRIBUTE_ELEMENT_COUNT {}", pa_attribute_rows(&lfs)));
    out.push(format!(
        "link: GL_VARYING_TOTAL_COMPONENTS {} ({} components)",
        l.varying_total_components(),
        l.total_components
    ));
    for (i, r) in l.rows[..l.varyings].iter().enumerate() {
        let from = f.vs_reg_of_in[r.first];
        let from = if from == SHC_VIV_NO_REG { "nothing (reads 0)".to_string() } else { format!("vs r{from}") };
        let parts: Vec<String> = (r.first..r.end)
            .map(|k| {
                let e = &f.inputs()[k];
                let lane = viv_lane(f.inputs(), k) as usize;
                let lanes = &"xyzw"[lane.min(4)..(lane + e.components as usize).min(4)];
                let name = String::from_utf8_lossy(viv_in_name(&lfs, k)).into_owned();
                let name = if e.is_pad() { "(pad)".to_string() } else { name };
                format!("{name}.{lanes} {}", interp_name(e.interp))
            })
            .collect();
        out.push(format!("row {i}: fs r{} <- {from}, {} lanes: {}", r.reg, r.components, parts.join(", ")));
    }
    if ps_temps > GC_MAX_TEMPS {
        out.push(format!(
            "refused: draw: the fragment shader needs {ps_temps} temporary registers; this part has {}",
            GC_MAX_TEMPS + 1
        ));
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_define_goes_after_the_version_line() {
        let d = [define_line("FOG").unwrap(), define_line("N=3").unwrap()];
        assert_eq!(d, ["#define FOG 1", "#define N 3"]);
        assert_eq!(
            with_defines("\n#version 300 es\nvoid main(){}\n", &d),
            "\n#version 300 es\n#define FOG 1\n#define N 3\nvoid main(){}\n"
        );
        assert_eq!(with_defines("void main(){}\n", &d), "#define FOG 1\n#define N 3\nvoid main(){}\n");
        assert!(define_line("1X").is_err());
        assert!(define_line("").is_err());
    }
}
