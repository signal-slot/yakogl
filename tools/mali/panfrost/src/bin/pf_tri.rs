// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_tri: one triangle on a panfrost Mali (arch 7, job manager) with
//! descriptors packed by the generated v7 packers (src/tri.rs,
//! src/frame.rs), from Mesa's shader binaries or a shader bundle
//! (src/bundle.rs).
//!
//!     pf_tri [--shaders BUNDLE] [--out DIR] [render node]
//!     pf_tri [--shaders BUNDLE] --dump FILE
//!
//! Without `--shaders` the programs are Mesa's compile of
//! tri/pf_tri.{vert,frag} (`Bundle::mesa_tri`); with it, the bundle's
//! (yakogl's compile, tri/*.bundle), and every shader fact the descriptors
//! take is the bundle's. The bundle's name picks the expected picture
//! (`tri::Scene`: pf_tri, pf_mix).
//!
//! The first form renders: it opens the node (as pf_probe does), creates
//! the four buffers (descriptors, code, the 64x64 linear RGBA8 target, a
//! 128 MiB tiler heap), packs the frame at the addresses the kernel chose,
//! fills the target with a sentinel, submits the vertex/tiler chain
//! (requirements 0) and then the fragment chain (`PANFROST_JD_REQ_FS`,
//! waiting on the first chain's syncobj), waits, and reads the target
//! back. It prints both jobs' header words (exception status by name,
//! first incomplete task, fault pointer), the first bytes of the target,
//! the centre and corner pixels and the coverage count, and writes
//! DIR/STEM.rgba (the target as read), DIR/STEM.ppm (flipped, GL's
//! origin at the bottom) and DIR/STEM.txt (the printed summary), STEM
//! `pf_tri` with Mesa's programs and `pf_tri-NAME` with bundle NAME's. DIR
//! is the current directory unless named.
//!
//! The last line is `pf_tri: PASS` when the target is the expected picture
//! (tri::check), else `pf_tri: FAIL (...)`. Exit status 0 pass, 1 fail, 2
//! when the device could not be opened or a call before the waits failed.
//!
//! `--dump FILE` needs no GPU: it packs the frame at fixed host addresses
//! and writes the buffers and chain heads for pf_decode (Mesa's pandecode;
//! tri_ref.sh compares its output with Mesa's own frame).

use std::fmt::Write as _;
use std::process::ExitCode;
use std::sync::atomic::{fence, Ordering};
use std::time::Duration;
use yakogl_mali_genxml::v7::JobHeader;
use yakogl_mali_panfrost::bundle::Bundle;
use yakogl_mali_panfrost::dev::{default_path, Bo, BoKind, Device, Submit, Waited};
use yakogl_mali_panfrost::frame::{dump, exception_name, HeapRange};
use yakogl_mali_panfrost::tri::{self, Addrs, Expect, Frame, Scene};
use yakogl_mali_panfrost::uapi::PANFROST_JD_REQ_FS;

const TIMEOUT: Duration = Duration::from_secs(5);
/// What the target holds before the frame: not the clear colour, so a
/// fragment job that never ran shows.
const SENTINEL: u8 = 0xee;
/// `drm_panfrost_param` TILER_FEATURES (uapi::PARAMS).
const PARAM_TILER_FEATURES: u32 = 10;
/// The Mali-G31's GPU id (GPU_PROD_ID 0x7093 << 16 | revision 0), the one
/// pf_decode tells pandecode for a host dump.
const G31_GPU_ID: u64 = 0x7093_0000;

fn open(node: Option<&str>) -> Result<Device, String> {
    if let Some(p) = node {
        return Device::open(p).map_err(|e| e.to_string());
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

struct Args {
    out: String,
    node: Option<String>,
    dump: Option<String>,
    shaders: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut a = Args { out: ".".into(), node: None, dump: None, shaders: None };
    let mut it = std::env::args().skip(1);
    while let Some(s) = it.next() {
        match s.as_str() {
            "--out" => a.out = it.next().ok_or("--out needs a directory")?,
            "--dump" => a.dump = Some(it.next().ok_or("--dump needs a file")?),
            "--shaders" => a.shaders = Some(it.next().ok_or("--shaders needs a bundle file")?),
            "-h" | "--help" => return Err(
                "usage: pf_tri [--shaders BUNDLE] [--out DIR] [render node] | pf_tri [--shaders BUNDLE] --dump FILE"
                    .into(),
            ),
            _ if a.node.is_none() && !s.starts_with('-') => a.node = Some(s),
            _ => return Err(format!("unexpected argument {s}")),
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    println!("pf_tri: build {}", yakogl_mali_panfrost::BUILD);
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            println!("pf_tri: cannot run: {e}");
            return ExitCode::from(2);
        }
    };
    let shaders = match programs(a.shaders.as_deref()) {
        Ok(s) => s,
        Err(e) => {
            println!("pf_tri: cannot run: {e}");
            return ExitCode::from(2);
        }
    };
    if let Some(file) = &a.dump {
        return match host_dump(file, &shaders) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                println!("pf_tri: cannot dump: {e}");
                ExitCode::from(2)
            }
        };
    }
    let dev = match open(a.node.as_deref()) {
        Ok(d) => d,
        Err(e) => {
            println!("pf_tri: cannot run: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&dev, &a.out, &shaders) {
        Ok(None) => {
            println!("pf_tri: PASS");
            ExitCode::SUCCESS
        }
        Ok(Some(why)) => {
            println!("pf_tri: FAIL ({why})");
            ExitCode::from(1)
        }
        Err(e) => {
            println!("pf_tri: cannot run: {e}");
            ExitCode::from(2)
        }
    }
}

/// The programs to draw with, their expected picture and the output files'
/// stem.
struct Programs {
    bundle: Bundle,
    scene: Scene,
    stem: String,
}

fn programs(file: Option<&str>) -> Result<Programs, String> {
    let Some(file) = file else {
        println!("shaders: Mesa 26.2.1's compile of tri/pf_tri.vert and .frag (tri_shaders.rs)");
        return Ok(Programs { bundle: Bundle::mesa_tri(), scene: Scene::Tri, stem: "pf_tri".into() });
    };
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let bundle = Bundle::parse(&text).map_err(|e| format!("{file}: {e}"))?;
    let scene = Scene::of(&bundle.name)?;
    println!(
        "shaders: {file}: {} for gpu id {:#x}, vertex {} bytes (varying program at {:#x}), fragment {} bytes",
        bundle.name,
        bundle.gpu_id,
        bundle.vs.stage.code.len(),
        bundle.vs.secondary_offset,
        bundle.fs.stage.code.len()
    );
    let stem = format!("pf_tri-{}", bundle.name);
    Ok(Programs { bundle, scene, stem })
}

/// The host addresses of a dump: Mesa's on the drm-shim for the same frame
/// (descriptors, code, target, heap), so a decode lines up with the
/// reference's where the layouts agree.
fn host_addrs() -> Addrs {
    Addrs {
        desc: 0xf7fe_3000,
        code: 0xf7ff_c000,
        color: 0xf7ff_3000,
        heap: HeapRange { base: 0xf800_0000, size: tri::HEAP_BYTES },
        tiler_features: 0x209,
    }
}

fn host_dump(file: &str, s: &Programs) -> Result<(), String> {
    let a = host_addrs();
    let f = tri::build(&a, &s.bundle)?;
    let color = vec![0u8; tri::COLOR_BYTES];
    let d = dump(
        G31_GPU_ID,
        &[f.idvs_job, f.fragment_job],
        &[("descriptors", f.desc.gpu, &f.desc.bytes), ("code", f.code.gpu, &f.code.bytes), ("target", a.color, &color)],
    );
    std::fs::write(file, d).map_err(|e| format!("{file}: {e}"))?;
    println!(
        "pf_tri: wrote {file}: descriptors {:#x}+{:#x}, code {:#x}, idvs job {:#x}, fragment job {:#x}",
        f.desc.gpu,
        f.desc.bytes.len(),
        f.code.gpu,
        f.idvs_job,
        f.fragment_job
    );
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A job's header after the run, one line.
fn header_line(name: &str, desc: &Bo<'_>, frame: &Frame, job: u64) -> Result<(String, bool), String> {
    let off = job - frame.desc.gpu;
    let b = desc.read(off, 32).map_err(|e| e.to_string())?;
    let h = JobHeader::unpack(&b[..32].try_into().expect("32 bytes")).map_err(|e| format!("{e:?}"))?;
    let code = h.exception_status & 0xff;
    let done = code == 0x01;
    Ok((
        format!(
            "{name} job {job:#x}: exception status {:#010x} ({} {code:#04x}), first incomplete task {:#x}, \
             fault pointer {:#x}; header {}",
            h.exception_status,
            exception_name(code),
            h.first_incomplete_task,
            h.fault_pointer,
            hex(&b)
        ),
        done,
    ))
}

fn run(dev: &Device, out: &str, s: &Programs) -> Result<Option<String>, String> {
    let e = |x: yakogl_mali_panfrost::dev::Error| x.to_string();
    let d = &dev.driver;
    println!("device {}: driver {} {}.{}.{}", dev.path, d.name, d.major, d.minor, d.patch);
    let gpu_id = dev.gpu_id().map_err(e)?;
    let tiler_features = dev.param(PARAM_TILER_FEATURES).map_err(e)?.unwrap_or(0) as u32;
    println!("gpu_id {gpu_id:#x}, TILER_FEATURES {tiler_features:#x} (max levels {})", (tiler_features >> 8) & 0xf);
    if gpu_id >> 28 != 7 {
        return Err(format!("gpu_id {gpu_id:#x} is not arch 7; this frame is v7's"));
    }
    if u64::from(s.bundle.gpu_id) != gpu_id {
        return Err(format!("the shaders were compiled for gpu id {:#x}, the device is {gpu_id:#x}", s.bundle.gpu_id));
    }

    let desc = dev.bo("descriptors", tri::DESC_BYTES as u32, BoKind::Data).map_err(e)?;
    let code = dev.bo("code", tri::CODE_BYTES as u32, BoKind::Code).map_err(e)?;
    let color = dev.bo("target", tri::COLOR_BYTES as u32, BoKind::Data).map_err(e)?;
    let heap = dev.bo("tiler heap", tri::HEAP_BYTES as u32, BoKind::Heap).map_err(e)?;
    for b in [&desc, &code, &color, &heap] {
        println!("bo {}: size {:#x} gpu {:#x}", b.label, b.size, b.gpu());
    }
    let a = Addrs {
        desc: desc.gpu().get(),
        code: code.gpu().get(),
        color: color.gpu().get(),
        heap: HeapRange { base: heap.gpu().get(), size: heap.size },
        tiler_features,
    };
    let f = tri::build(&a, &s.bundle).map_err(|x| format!("building the frame: {x}"))?;
    desc.write(0, &f.desc.bytes).map_err(e)?;
    code.write(0, &f.code.bytes).map_err(e)?;
    color.write(0, &vec![SENTINEL; tri::COLOR_BYTES]).map_err(e)?;
    println!("idvs job {:#x}, fragment job {:#x}", f.idvs_job, f.fragment_job);
    for (name, gpu, len) in &f.desc.regions {
        println!("  {name}: {gpu:#x}+{len:#x}");
    }
    // The CPU's writes go through write-combined mappings; order them
    // before the submits.
    fence(Ordering::SeqCst);

    let vtc_done = dev.syncobj().map_err(e)?;
    let frag_done = dev.syncobj().map_err(e)?;
    let all: [&Bo<'_>; 4] = [&desc, &code, &color, &heap];
    dev.submit(&Submit {
        jc: desc.at(f.idvs_job - a.desc).map_err(e)?,
        bos: &all,
        requirements: 0,
        in_syncs: &[],
        out_sync: Some(&vtc_done),
    })
    .map_err(e)?;
    // Mesa orders the two by the buffers' implicit fences (the target and
    // the heap are in both lists); the explicit wait states it.
    dev.submit(&Submit {
        jc: desc.at(f.fragment_job - a.desc).map_err(e)?,
        bos: &all,
        requirements: PANFROST_JD_REQ_FS,
        in_syncs: &[&vtc_done],
        out_sync: Some(&frag_done),
    })
    .map_err(e)?;
    println!("submitted");

    let mut fails = Vec::new();
    for (name, s) in [("vertex/tiler", &vtc_done), ("fragment", &frag_done)] {
        let w = s.wait(TIMEOUT).map_err(e)?;
        println!("{name} syncobj: {w:?}");
        if w == Waited::TimedOut {
            fails.push(format!("the {name} chain did not finish within {TIMEOUT:?}"));
        }
    }
    let wb = color.wait(TIMEOUT).map_err(e)?;
    println!("WAIT_BO target: {wb:?}");
    fence(Ordering::SeqCst);
    for (name, job) in [("idvs", f.idvs_job), ("fragment", f.fragment_job)] {
        let (line, done) = header_line(name, &desc, &f, job)?;
        println!("{line}");
        if !done {
            fails.push(format!("the {name} job did not end DONE"));
        }
    }

    let rgba = color.read(0, tri::COLOR_BYTES).map_err(e)?;
    let mut txt = String::new();
    let px = |x: u32, y: u32| {
        let o = (y * tri::ROW_STRIDE + 4 * x) as usize;
        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
    };
    let v = tri::check(s.scene, &rgba);
    let _ = writeln!(txt, "target {}x{} RGBA8 linear, row 0 = window y 0", tri::WIDTH, tri::HEIGHT);
    let _ = writeln!(txt, "first 64 bytes: {}", hex(&rgba[..64]));
    for (name, x, y) in [("centre", 32, 32), ("corner", 0, 0), ("corner", 63, 63)] {
        let _ = writeln!(txt, "{name} pixel ({x},{y}): {:?}, expected {:?}", px(x, y), tri::expected(s.scene, x, y));
    }
    let sentinel = rgba.chunks(4).filter(|p| p.iter().all(|&b| b == SENTINEL)).count();
    let clear = rgba.chunks(4).filter(|p| *p == tri::CLEAR).count();
    let _ = writeln!(
        txt,
        "coverage: {} pixels with alpha 255 (expected {} to {}); {clear} clear-colour pixels, {sentinel} untouched (sentinel)",
        v.covered,
        v.covered_sure,
        v.covered_sure + v.covered_either
    );
    let _ = writeln!(txt, "mismatches: {}", v.mismatches.len());
    for (x, y, got, want) in v.mismatches.iter().take(16) {
        let want = match want {
            Expect::Clear => format!("clear {:?}", tri::CLEAR),
            Expect::Covered(c) | Expect::Either(c) => format!("{:?}", c.map(|c| c.round() as u8)),
        };
        let _ = writeln!(txt, "  ({x},{y}): got {got:?}, expected {want}");
    }
    print!("{txt}");
    if !v.pass() {
        fails.push(format!(
            "{} pixels differ from the expected picture, {} covered (expected {} to {})",
            v.mismatches.len(),
            v.covered,
            v.covered_sure,
            v.covered_sure + v.covered_either
        ));
    }
    write_outputs(out, &s.stem, &rgba, &txt)?;
    Ok(if fails.is_empty() { None } else { Some(fails.join("; ")) })
}

fn write_outputs(dir: &str, stem: &str, rgba: &[u8], txt: &str) -> Result<(), String> {
    let p = |n: &str| format!("{dir}/{stem}.{n}");
    let w = |n: &str, b: &[u8]| std::fs::write(p(n), b).map_err(|x| format!("{}: {x}", p(n)));
    w("rgba", rgba)?;
    let mut ppm = format!("P6\n{} {}\n255\n", tri::WIDTH, tri::HEIGHT).into_bytes();
    for y in (0..tri::HEIGHT).rev() {
        for x in 0..tri::WIDTH {
            let o = (y * tri::ROW_STRIDE + 4 * x) as usize;
            ppm.extend_from_slice(&rgba[o..o + 3]);
        }
    }
    w("ppm", &ppm)?;
    w("txt", txt.as_bytes())?;
    println!("wrote {} {} {}", p("rgba"), p("ppm"), p("txt"));
    Ok(())
}
