// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_probe: what a panfrost device reports, and the smallest submit that
//! proves the submit path without a generated descriptor.
//!
//!     pf_probe [render node]
//!
//! With no argument it opens `YAKOGL_MALI_DEV` if set, else the first of
//! /dev/dri/renderD128..135 that panfrost drives. It prints the driver
//! version and every GET_PARAM of the header (a parameter the kernel does
//! not know prints as absent), then:
//!
//! 1. creates a job buffer and a target buffer (NOEXEC) and a tiler-heap
//!    buffer (HEAP|NOEXEC), prints the GPU address the kernel chose for each
//!    and checks GET_BO_OFFSET against it;
//! 2. MADVISE WILLNEED on both mapped buffers (prints `retained`);
//! 3. fills the target with a sentinel, packs one Write Value job
//!    (Immediate 64, src/job.rs) whose address is the target's, at the job
//!    buffer's kernel-chosen address, and submits it (requirements 0: the
//!    vertex/tiler slot) with both buffers and an out syncobj;
//! 4. waits on the syncobj and on WAIT_BO of the target, reads the target
//!    and the job header's status words back.
//!
//! The last line is `pf_probe: PASS` when the target holds the value, else
//! `pf_probe: FAIL (...)`. Exit status 0 pass, 1 fail, 2 when the device
//! could not be opened or a call before the submit failed.

use std::process::ExitCode;
use std::sync::atomic::{fence, Ordering};
use std::time::Duration;
use yakogl_mali_panfrost::dev::{default_path, BoKind, Device, Submit, Waited};
use yakogl_mali_panfrost::job::{header_status, WriteValueJob, WRITE_VALUE_JOB_BYTES};

/// The value the GPU writes: every byte different, so a swapped or
/// truncated half shows. The target starts as its complement.
const VALUE: u64 = 0x5941_4b4f_474c_0731;
/// Where in the target buffer the value goes (8-byte aligned).
const TARGET_OFFSET: u64 = 0x100;
const TIMEOUT: Duration = Duration::from_secs(5);

fn open() -> Result<Device, String> {
    if let Some(p) = std::env::args().nth(1) {
        return Device::open(&p).map_err(|e| e.to_string());
    }
    if std::env::var_os("YAKOGL_MALI_DEV").is_some() {
        return Device::open(&default_path()).map_err(|e| e.to_string());
    }
    let mut tried = Vec::new();
    for n in 128..136 {
        let p = format!("/dev/dri/renderD{n}");
        if !std::path::Path::new(&p).exists() {
            continue;
        }
        match Device::open(&p) {
            Ok(d) => return Ok(d),
            Err(e) => tried.push(e.to_string()),
        }
    }
    Err(if tried.is_empty() {
        "no /dev/dri/renderD128..135 exists".into()
    } else {
        format!("no panfrost render node: {}", tried.join("; "))
    })
}

fn main() -> ExitCode {
    println!("pf_probe: build {}", yakogl_mali_panfrost::BUILD);
    let dev = match open() {
        Ok(d) => d,
        Err(e) => {
            println!("pf_probe: cannot run: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&dev) {
        Ok(None) => {
            println!("pf_probe: PASS");
            ExitCode::SUCCESS
        }
        Ok(Some(why)) => {
            println!("pf_probe: FAIL ({why})");
            ExitCode::from(1)
        }
        Err(e) => {
            println!("pf_probe: cannot run: {e}");
            ExitCode::from(2)
        }
    }
}

/// `Ok(None)` pass, `Ok(Some(why))` fail after the submit, `Err` a call
/// before or at the submit failed.
fn run(dev: &Device) -> Result<Option<String>, yakogl_mali_panfrost::dev::Error> {
    let d = &dev.driver;
    println!("device {}: driver {} {}.{}.{} ({}, {})", dev.path, d.name, d.major, d.minor, d.patch, d.date, d.desc);
    for (i, name, v) in dev.params()? {
        match v {
            Some(v) => println!("param {i:2} {name} {v:#x}"),
            None => println!("param {i:2} {name} absent (EINVAL)"),
        }
    }
    let gpu_id = dev.gpu_id()?;
    // Mesa's pan_arch: bits 31:28 of this id, but for the Midgard product
    // ids it lists (src/panfrost/model/pan_model.h:101-117).
    println!("gpu_id {gpu_id:#x} (GPU_PROD_ID << 16 | GPU_REVISION), bits 31:28 {}", gpu_id >> 28);

    let job = dev.bo("job", 4096, BoKind::Data)?;
    let target = dev.bo("target", 4096, BoKind::Data)?;
    let heap = dev.bo("heap", 1, BoKind::Heap)?;
    let mut fails = Vec::new();
    for b in [&job, &target, &heap] {
        let k = b.kernel_offset()?;
        println!(
            "bo {}: handle {} size {:#x} flags {:#x} gpu {:#x} (GET_BO_OFFSET {k:#x})",
            b.label,
            b.handle,
            b.size,
            b.kind.flags(),
            b.gpu(),
        );
        if k != b.gpu().get() {
            fails.push(format!("{}: GET_BO_OFFSET {k:#x} differs from CREATE_BO's {:#x}", b.label, b.gpu()));
        }
    }
    for b in [&job, &target] {
        println!("bo {}: MADVISE WILLNEED retained {}", b.label, b.madvise(true)?);
    }
    drop(heap);

    let dst = target.at(TARGET_OFFSET)?;
    target.write(TARGET_OFFSET, &(!VALUE).to_le_bytes())?;
    let wv = WriteValueJob { index: 1, dependency_1: 0, dependency_2: 0, next: 0, address: dst.get(), value: VALUE };
    let bytes = wv.pack();
    job.write(0, &bytes)?;
    println!(
        "job at {:#x}: write value {VALUE:#018x} to {dst:#x}; bytes {}",
        job.gpu(),
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    // The CPU's writes go through a write-combined mapping; order them
    // before the submit.
    fence(Ordering::SeqCst);
    let done = dev.syncobj()?;
    dev.submit(&Submit {
        jc: job.gpu(),
        bos: &[&job, &target],
        requirements: 0,
        in_syncs: &[],
        out_sync: Some(&done),
    })?;
    println!("submitted");
    let w = done.wait(TIMEOUT)?;
    println!("syncobj wait: {w:?}");
    let wb = target.wait(TIMEOUT)?;
    println!("WAIT_BO target: {wb:?}");
    fence(Ordering::SeqCst);
    let back = job.read(0, WRITE_VALUE_JOB_BYTES)?;
    let (status, first_incomplete) = header_status(&back);
    println!("job header after the run: exception status {status:#x}, first incomplete task {first_incomplete:#x}");
    let got = u64::from_le_bytes(target.read(TARGET_OFFSET, 8)?.try_into().expect("eight bytes"));
    println!("target {dst:#x}: {got:#018x} (expected {VALUE:#018x}, sentinel {:#018x})", !VALUE);
    if w == Waited::TimedOut {
        fails.push(format!("the syncobj did not signal within {TIMEOUT:?}"));
    }
    if wb == Waited::TimedOut {
        fails.push(format!("WAIT_BO did not finish within {TIMEOUT:?}"));
    }
    if got != VALUE {
        fails.push(format!("target holds {got:#018x}, not {VALUE:#018x}"));
    }
    Ok(if fails.is_empty() { None } else { Some(fails.join("; ")) })
}
