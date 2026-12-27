// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! jm_ref_cut: Mesa's frame for one jm_ref scene, from the pandecode trace
//! with memory dumps that the `--gpu g31` drm-shim wrote
//! (tools/mali/panfrost/jm_ref.sh), cut to the memory the walk reads
//! (src/jm_walk.rs): the committed excerpt tests/jm_ref.rs compares the
//! library's arch-7 builder with.
//!
//!     jm_ref_cut <scene name> <trace> [<trace of another run> ...] > <scene>.mem
//!
//! A byte that another run of the same scene left with another value (or
//! not at all) is written as not defined (`..`, src/jm_walk.rs `Excerpt`).
//!     jm_ref_cut --lines <trace or .mem>      (the walk's lines, to read)

use std::process::ExitCode;
use yakogl_mali_panfrost::jm_walk::{walk, Excerpt, Memory};

fn load(path: &str) -> Result<Vec<(u64, Memory)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    if path.ends_with(".mem") {
        Excerpt::parse(&text)
    } else {
        Memory::from_pandecode(&text)
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args {
        [flag, path] if flag == "--lines" => {
            let chains = load(path)?;
            let refs: Vec<(u64, &Memory)> = chains.iter().map(|(h, m)| (*h, m)).collect();
            for l in walk(&refs) {
                println!("{l}");
            }
            Ok(())
        }
        [scene, path, others @ ..] if scene != "--lines" => {
            let chains = load(path)?;
            let runs = others.iter().map(|p| load(p)).collect::<Result<Vec<_>, _>>()?;
            for (k, r) in runs.iter().enumerate() {
                let heads: Vec<u64> = r.iter().map(|c| c.0).collect();
                if heads != chains.iter().map(|c| c.0).collect::<Vec<_>>() {
                    return Err(format!("{}: other chain heads than {path}'s", others[k]));
                }
            }
            let refs: Vec<(u64, &Memory)> = chains.iter().map(|(h, m)| (*h, m)).collect();
            let _ = walk(&refs);
            println!("# SPDX-License-Identifier: Apache-2.0");
            println!("# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.");
            println!("# jm_ref scene {scene}: Mesa 26.2.1's frame on the --gpu g31 drm-shim,");
            println!("# the memory jm_walk reads (tools/mali/panfrost/jm_ref.sh writes this file)");
            for (i, (head, _)) in chains.iter().enumerate() {
                println!("chain {i} {head:x}");
            }
            for (i, (_, mem)) in chains.iter().enumerate() {
                let others: Vec<&Memory> = runs.iter().map(|r| &r[i].1).collect();
                for r in Excerpt::rows(i, mem, &others, &mem.touched()) {
                    println!("{r}");
                }
            }
            Ok(())
        }
        _ => Err("usage: jm_ref_cut <scene> <trace> [<trace> ...] | jm_ref_cut --lines <trace or .mem>".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("jm_ref_cut: {e}");
            ExitCode::from(2)
        }
    }
}
