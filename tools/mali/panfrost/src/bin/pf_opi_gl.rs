// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_opi_gl: the Orange Pi Zero 2W image `opi_gl_tri`'s GL program on the
//! same GPU under Linux ([`yakogl_mali_panfrost::opi_gl`]): the picture's
//! check and the CRC-32 the image's console line can be compared with.
//!
//!     pf_opi_gl [picture.ppm]
//!
//! The last line is `pf_opi_gl: PASS`, `FAIL` or `ERROR <why>`; exit 0 on
//! PASS, 1 otherwise.

use std::process::ExitCode;

use yakogl_mali_panfrost::{opi_gl, osal};

fn run() -> Result<bool, String> {
    let ppm = std::env::args_os().nth(1);
    osal::install();
    let d = opi_gl::run(opi_gl::quiet)?;
    let (wrong, crc) = opi_gl::check(&d);
    println!("pf_opi_gl: step {}, {wrong} points wrong, CRC-32 0x{crc:08x}", d.step);
    if let Some(path) = ppm {
        let mut out = format!("P6\n{} {}\n255\n", opi_gl::WIDTH, opi_gl::HEIGHT).into_bytes();
        out.extend(opi_gl::pixels(&d).chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(&path, out).map_err(|e| format!("{}: {e}", std::path::Path::new(&path).display()))?;
    }
    Ok(d.step == 0 && wrong == 0)
}

fn main() -> ExitCode {
    let (word, code) = match run() {
        Ok(true) => ("PASS".into(), ExitCode::SUCCESS),
        Ok(false) => ("FAIL".into(), ExitCode::FAILURE),
        Err(e) => (format!("ERROR {e}"), ExitCode::FAILURE),
    };
    println!("pf_opi_gl: {word}");
    code
}
