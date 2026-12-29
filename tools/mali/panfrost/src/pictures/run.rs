// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The command line of `pf_app` and `mesa_app`. `run` draws each picture in
//! a child process of its own, so a crash, a hang or a GPU that needs a
//! reset costs that picture and not the rest, and writes under `--out`:
//!
//! - `<picture>.ppm`: the colours; `<picture>.a.pgm`: the alpha channel,
//!   when it is not 255 everywhere;
//! - `results.tsv`: a line per picture ([`HEADER`]), synced as it is
//!   written;
//! - `run.txt`: the program, its build, GL_RENDERER and GL_VERSION;
//! - `log/<picture>.log`: all the child said.
//!
//! The status is `ok`; `refused` (a shader, a program or a draw the
//! implementation does not take: the detail names it); `gl-error`; `fault`
//! or `job-timeout` (what the jobs' headers said, YakoGL only) or `lost`;
//! `error` (no context, no file); `crash`; `hang` (killed after `--timeout`).
//! A picture is written whenever the frame was read back, whatever the
//! status. Mesa's own faults do not reach a program: `kernel` counts the
//! lines panfrost wrote to the kernel log while the picture was drawn
//! (`-` when the log cannot be read; it needs root).

use super::draw::{Cx, SIZE};
use super::gl::*;
use super::kms;
use super::scenes::{all, Scene};
use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

pub const HEADER: &str = "picture\tstatus\tcompile_ms\tfirst_ms\tdraw_ms\tgl_error\trefused\tfaults\ttimeouts\tlost\tkernel\tinputs\tunsteady\tdetail";

/// What a GL implementation can say about its own work.
#[derive(Default)]
pub struct Health {
    pub refused: u32,
    pub faults: u32,
    pub timeouts: u32,
    pub lost: u32,
    pub detail: String,
}

pub trait Backend {
    fn name(&self) -> &'static str;
    /// A current ES 3.0 context.
    fn open(&self, options: &[String]) -> Result<Gl, String>;
    /// What happened since [`Backend::open`].
    fn health(&self) -> Health {
        Health::default()
    }
}

fn usage(name: &str) -> String {
    format!(
        "{name} list                          the pictures' names
{name} run --out DIR [--only A,B] [--timeout S] [options of the GL]
                                     draw them (A: a picture, pbr_h, or an effect, pbr)
{name} modes                         the screen's connector and the mode that would be set
{name} screen DIR [DIR2] [--only A,B] [--seconds S] [--loops N] [--to FILE.ppm]
                                     page through the pictures of a run on the screen; with
                                     two runs: side by side, and 16 times their difference; --to:
                                     the first page into a file, no screen; --loops 0: until
                                     SIGTERM or Ctrl-C"
    )
}

/// The arguments: the options with a value, the rest in order.
struct Args {
    plain: Vec<String>,
    options: Vec<String>,
}

impl Args {
    fn take(&mut self, name: &str) -> Option<String> {
        let i = self.options.iter().position(|o| o.starts_with(&format!("{name}=")))?;
        Some(self.options.remove(i)[name.len() + 1..].to_string())
    }
    fn number(&mut self, name: &str, default: f64) -> Result<f64, String> {
        self.take(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name} {v}: not a number")))
    }
}

fn chosen(only: Option<String>) -> Result<Vec<&'static Scene>, String> {
    let Some(only) = only else {
        return Ok(all().collect());
    };
    let mut o: Vec<&Scene> = vec![];
    for w in only.split(',').filter(|w| !w.is_empty()) {
        let n = o.len();
        o.extend(all().filter(|s| s.name == w || s.name.rsplit_once('_').is_some_and(|(e, _)| e == w)));
        if o.len() == n {
            return Err(format!("no picture {w}"));
        }
    }
    Ok(o)
}

/// `main` of both programs.
pub fn main(be: &dyn Backend) -> ExitCode {
    let mut args = Args { plain: vec![], options: vec![] };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--mock" {
            args.options.push(a);
        } else if a.starts_with("--") && !a.contains('=') {
            let Some(v) = it.next() else {
                eprintln!("{a} needs a value\n{}", usage(be.name()));
                return ExitCode::from(2);
            };
            args.options.push(format!("{a}={v}"));
        } else if a.starts_with("--") {
            args.options.push(a);
        } else {
            args.plain.push(a);
        }
    }
    let r = match args.plain.first().map(String::as_str) {
        Some("list") => {
            all().for_each(|s| println!("{}", s.name));
            Ok(true)
        }
        Some("run") => run(be, args),
        Some("one") => one(be, args),
        Some("modes") => kms::describe().map(|()| true),
        Some("screen") => screen(args),
        _ => Err(usage(be.name())),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{}: {e}", be.name());
            ExitCode::from(2)
        }
    }
}

/* ---- the child: one picture --------------------------------------------- */

struct Row {
    compile: f64,
    first: f64,
    draw: f64,
    error: u32,
    inputs: u64,
    unsteady: usize,
}

fn one(be: &dyn Backend, mut a: Args) -> Result<bool, String> {
    let out = PathBuf::from(a.take("--out").ok_or("one: no --out")?);
    let name = a.plain.get(1).cloned().unwrap_or_default();
    let scene = all().find(|s| s.name == name).ok_or("one: no such picture")?;
    let mut row = Row { compile: 0.0, first: 0.0, draw: 0.0, error: 0, inputs: 0, unsteady: 0 };
    let r = be.open(&a.options).map_err(|e| ("error", e)).and_then(|gl| {
        // SAFETY: a string of the current context, or null.
        let word = |w| unsafe {
            let p = (gl.glGetString)(w);
            if p.is_null() {
                String::from("?")
            } else {
                std::ffi::CStr::from_ptr(p.cast()).to_string_lossy().into_owned()
            }
        };
        println!("@gl\t{} | {}", word(RENDERER), word(VERSION));
        picture(&gl, scene, &out, &mut row)
    });
    let h = be.health();
    let (mut status, mut detail) = match r {
        Ok(notes) => ("ok", notes),
        Err((s, d)) => (s, d),
    };
    if h.faults > 0 {
        status = "fault";
    } else if h.timeouts > 0 {
        status = "job-timeout";
    } else if h.lost > 0 {
        status = "lost";
    } else if h.refused > 0 {
        status = "refused";
    } else if row.error != 0 && status == "ok" {
        status = "gl-error";
    }
    if !h.detail.is_empty() && detail != h.detail {
        detail = if detail.is_empty() { h.detail } else { format!("{detail}; {}", h.detail) };
    }
    println!(
        "@row\t{status}\t{:.1}\t{:.1}\t{:.1}\t{:#x}\t{}\t{}\t{}\t{}\t{{kernel}}\t{}\t{}\t{}",
        row.compile,
        row.first,
        row.draw,
        row.error,
        h.refused,
        h.faults,
        h.timeouts,
        h.lost,
        if row.inputs == 0 { "-".into() } else { format!("{:016x}", row.inputs) },
        row.unsteady,
        detail.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    Ok(status == "ok")
}

fn first_error(gl: &Gl) -> u32 {
    let mut first = 0;
    for _ in 0..16 {
        // SAFETY: a plain GL call.
        match unsafe { (gl.glGetError)() } {
            0 => break,
            e if first == 0 => first = e,
            _ => {}
        }
    }
    first
}

/// Set the scene up, draw it twice (the first frame holds what an
/// implementation puts off to the first draw), read both back, write the
/// second.
fn picture(gl: &Gl, s: &Scene, out: &Path, row: &mut Row) -> Result<String, (&'static str, String)> {
    let side = SIZE as i32;
    let (mut fbo, mut rb) = (0, [0u32; 2]);
    // SAFETY: plain GL calls on the current context.
    unsafe {
        (gl.glPixelStorei)(UNPACK_ALIGNMENT, 1);
        (gl.glGenFramebuffers)(1, &mut fbo);
        (gl.glBindFramebuffer)(FRAMEBUFFER, fbo);
        (gl.glGenRenderbuffers)(2, rb.as_mut_ptr());
        for (r, format, at) in [(rb[0], 0x8058 /* RGBA8 */, COLOR0), (rb[1], DEPTH_COMPONENT24, DEPTH_ATTACHMENT)] {
            (gl.glBindRenderbuffer)(RENDERBUFFER, r);
            (gl.glRenderbufferStorage)(RENDERBUFFER, format, side, side);
            (gl.glFramebufferRenderbuffer)(FRAMEBUFFER, at, RENDERBUFFER, r);
        }
        let st = (gl.glCheckFramebufferStatus)(FRAMEBUFFER);
        if st != COMPLETE {
            return Err(("error", format!("the picture's framebuffer: status {st:#x}")));
        }
    }
    let c = Cx {
        gl,
        vs: s.vs,
        fs: s.fs,
        fbo,
        inputs: Cell::new(0xcbf2_9ce4_8422_2325),
        compile_ms: Cell::new(0.0),
        notes: RefCell::new(vec![]),
    };
    let frame = (s.setup)(&c);
    row.compile = c.compile_ms.get();
    let frame = frame.map_err(|e| ("refused", e))?;
    let shot = || {
        let t = Instant::now();
        frame(&c);
        let mut px = vec![0u8; SIZE * SIZE * 4];
        // SAFETY: a buffer of the size read.
        unsafe {
            (gl.glFinish)();
            let ms = t.elapsed().as_secs_f64() * 1e3;
            (gl.glReadPixels)(0, 0, side, side, RGBA, UNSIGNED_BYTE, px.as_mut_ptr().cast());
            (px, ms)
        }
    };
    // SAFETY: as above.
    unsafe { (gl.glFinish)() };
    let (a, first) = shot();
    row.inputs = c.inputs.get();
    let (b, draw) = shot();
    (row.first, row.draw, row.error) = (first, draw, first_error(gl));
    row.unsteady = a.chunks(4).zip(b.chunks(4)).filter(|(p, q)| p != q).count();
    write_picture(out, s.name, &b).map_err(|e| ("error", format!("{}: {e}", out.display())))?;
    let notes = c.notes.borrow().join("; ");
    Ok(notes)
}

fn write_picture(out: &Path, name: &str, px: &[u8]) -> std::io::Result<()> {
    let mut ppm = format!("P6\n{SIZE} {SIZE}\n255\n").into_bytes();
    let mut pgm = format!("P5\n{SIZE} {SIZE}\n255\n").into_bytes();
    /* GL's first row is the bottom one */
    for row in px.chunks(SIZE * 4).rev() {
        for p in row.chunks(4) {
            ppm.extend(&p[..3]);
            pgm.push(p[3]);
        }
    }
    fs::write(out.join(format!("{name}.ppm")), ppm)?;
    if px.chunks(4).any(|p| p[3] != 255) {
        fs::write(out.join(format!("{name}.a.pgm")), pgm)?;
    }
    Ok(())
}

/* ---- the parent --------------------------------------------------------- */

/// The kernel log from now on.
struct Kernel(Option<File>);

impl Kernel {
    fn open() -> Kernel {
        let f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open("/dev/kmsg").ok();
        if let Some(f) = &f {
            use std::os::fd::AsRawFd;
            // SAFETY: a file this holds.
            unsafe { libc::lseek(f.as_raw_fd(), 0, libc::SEEK_END) };
        }
        Kernel(f)
    }
    /// panfrost's lines since the last call; None when unreadable.
    fn lines(&mut self) -> Option<Vec<String>> {
        let f = self.0.as_mut()?;
        let (mut o, mut b) = (vec![], [0u8; 8192]);
        loop {
            match f.read(&mut b) {
                Ok(0) => break,
                Ok(n) => {
                    let l = String::from_utf8_lossy(&b[..n]).into_owned();
                    if l.contains("panfrost") {
                        o.push(l.lines().next().unwrap_or_default().to_string());
                    }
                }
                /* EPIPE: records were overwritten; the next read goes on */
                Err(e) if e.raw_os_error() == Some(libc::EPIPE) => {}
                Err(_) => break,
            }
        }
        Some(o)
    }
}

fn run(be: &dyn Backend, mut a: Args) -> Result<bool, String> {
    let out = PathBuf::from(a.take("--out").ok_or_else(|| usage(be.name()))?);
    let scenes = chosen(a.take("--only"))?;
    let limit = Duration::from_secs_f64(a.number("--timeout", 60.0)?.clamp(1.0, 86400.0));
    let io = |e: std::io::Error| format!("{}: {e}", out.display());
    fs::create_dir_all(out.join("log")).map_err(io)?;
    /* a second run into the directory keeps the lines of the pictures it
     * does not draw */
    let tsv = out.join("results.tsv");
    let mut kept: Vec<String> = fs::read_to_string(&tsv).unwrap_or_default().lines().skip(1).map(Into::into).collect();
    kept.retain(|l| !scenes.iter().any(|s| l.split('\t').next() == Some(s.name)));
    let mut f = File::create(&tsv).map_err(io)?;
    writeln!(f, "{HEADER}").map_err(io)?;
    for l in &kept {
        writeln!(f, "{l}").map_err(io)?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut kernel = Kernel::open();
    let (mut ok, mut said) = (0, String::new());
    for s in &scenes {
        for old in ["ppm", "a.pgm"] {
            let _ = fs::remove_file(out.join(format!("{}.{old}", s.name)));
        }
        let path = out.join("log").join(format!("{}.log", s.name));
        let log = File::create(&path).map_err(io)?;
        let mut child = Command::new(&exe)
            .args(["one", s.name])
            .arg(format!("--out={}", out.display()))
            .args(&a.options)
            .stdin(Stdio::null())
            .stderr(log.try_clone().map_err(io)?)
            .stdout(log)
            .spawn()
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        let end = loop {
            if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
                break Some(st);
            }
            if start.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        let text = String::from_utf8_lossy(&fs::read(&path).map_err(io)?).into_owned();
        let bad = |status: &str, why: String| format!("{status}\t-\t-\t-\t-\t-\t-\t-\t-\t{{kernel}}\t-\t-\t{why}");
        let last = text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().replace('\t', " ");
        let row = match end {
            None => bad("hang", format!("no end within {} s; last line: {last}", limit.as_secs())),
            Some(st) => match text.lines().find_map(|l| l.strip_prefix("@row\t")) {
                Some(r) => r.to_string(),
                None => bad(
                    "crash",
                    match st.signal() {
                        Some(n) => format!("signal {n}; last line: {last}"),
                        None => format!("exit {}; last line: {last}", st.code().unwrap_or(-1)),
                    },
                ),
            },
        };
        let k = kernel.lines();
        if let Some(k) = k.as_ref().filter(|k| !k.is_empty()) {
            let mut l = fs::OpenOptions::new().append(true).open(&path).map_err(io)?;
            writeln!(l, "kernel:\n{}", k.join("\n")).map_err(io)?;
        }
        let row = row.replace("{kernel}", &k.map_or("-".into(), |k| k.len().to_string()));
        if let Some(g) = text.lines().find_map(|l| l.strip_prefix("@gl\t")).filter(|g| *g != said) {
            said = g.to_string();
            println!("{}: {said}", be.name());
            let t = format!("{} {}\n{said}\n", be.name(), crate::BUILD);
            fs::write(out.join("run.txt"), t).map_err(io)?;
        }
        ok += usize::from(row.starts_with("ok\t"));
        writeln!(f, "{}\t{row}", s.name).and_then(|()| f.sync_all()).map_err(io)?;
        let w: Vec<&str> = row.split('\t').collect();
        println!("{:12} {:11} compile {:>7} ms, draw {:>7} ms  {}", s.name, w[0], w[1], w[3], w[12]);
    }
    println!("{}: {ok} of {} pictures ok, in {}", be.name(), scenes.len(), out.display());
    Ok(ok == scenes.len())
}

/* ---- the screen --------------------------------------------------------- */

/// A `.ppm` this program wrote.
fn read_ppm(p: &Path) -> Option<Vec<u8>> {
    let b = fs::read(p).ok()?;
    let head = format!("P6\n{SIZE} {SIZE}\n255\n");
    let px = b.strip_prefix(head.as_bytes())?;
    (px.len() == SIZE * SIZE * 3).then(|| px.to_vec())
}

fn screen(mut a: Args) -> Result<bool, String> {
    let seconds = a.number("--seconds", 4.0)?.clamp(0.1, 86400.0);
    let loops = a.number("--loops", 1.0)? as u64;
    let scenes = chosen(a.take("--only"))?;
    let file = a.take("--to");
    if let Some(o) = a.options.first() {
        return Err(format!("screen: unknown option {o}"));
    }
    let dirs: Vec<PathBuf> = a.plain[1..].iter().map(PathBuf::from).collect();
    if dirs.is_empty() || dirs.len() > 2 {
        return Err("screen takes one or two directories a run wrote".into());
    }
    let who: Vec<String> = dirs
        .iter()
        .map(|d| {
            let t = fs::read_to_string(d.join("run.txt")).unwrap_or_default();
            if t.starts_with("mesa_app") {
                "MESA".into()
            } else {
                "YAKOGL".into()
            }
        })
        .collect();
    let rows: Vec<String> =
        dirs.iter().map(|d| fs::read_to_string(d.join("results.tsv")).unwrap_or_default()).collect();
    let status = |k: usize, name: &str| {
        rows[k]
            .lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .find(|w| w.len() > 1 && w[0] == name)
            .map_or("NOT DRAWN".to_string(), |w| w[1].to_uppercase())
    };
    if !scenes.iter().any(|s| dirs.iter().any(|d| d.join(format!("{}.ppm", s.name)).exists())) {
        return Err("no picture in these directories".into());
    }
    kms::catch_signals();
    let mut screen = if file.is_some() { None } else { Some(kms::Screen::open()?) };
    if let Some(s) = &screen {
        println!("screen: {}", s.what);
    }
    let mut round = 0;
    'show: while loops == 0 || round < loops {
        for (i, s) in scenes.iter().enumerate() {
            let px: Vec<Option<Vec<u8>>> = dirs.iter().map(|d| read_ppm(&d.join(format!("{}.ppm", s.name)))).collect();
            let mut panels: Vec<(String, Option<Vec<u8>>)> = vec![];
            for (k, p) in px.iter().enumerate() {
                let st = status(k, s.name);
                panels.push((if st == "OK" { who[k].clone() } else { format!("{} {st}", who[k]) }, p.clone()));
            }
            if let [Some(p), Some(q)] = &px[..] {
                let most = p.iter().zip(q).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                let d = p.iter().zip(q).map(|(a, b)| a.abs_diff(*b).saturating_mul(16)).collect();
                panels.push((format!("DIFF X16 MAX {most}"), Some(d)));
            }
            let title = format!("{}  {}/{}", s.name, i + 1, scenes.len());
            let Some(screen) = &mut screen else {
                let (w, h) = (1920, 1080);
                let mut px = vec![0u32; w * h];
                compose(&mut kms::Canvas { w, h, stride: w, px: &mut px }, &title, &panels);
                let mut o = format!("P6\n{w} {h}\n255\n").into_bytes();
                px.iter().for_each(|p| o.extend(&p.to_be_bytes()[1..]));
                let f = file.unwrap_or_default();
                return fs::write(&f, o).map(|()| true).map_err(|e| format!("{f}: {e}"));
            };
            screen.show(|canvas| compose(canvas, &title, &panels))?;
            println!("screen: {}", s.name);
            let t = Instant::now();
            while t.elapsed().as_secs_f64() < seconds {
                if kms::stopped() {
                    break 'show;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        round += 1;
    }
    drop(screen);
    println!("screen: given back");
    Ok(true)
}

/// A title and up to three pictures side by side, each scaled (bilinear) to
/// the largest square that fits, with its label under it.
fn compose(c: &mut kms::Canvas, title: &str, panels: &[(String, Option<Vec<u8>>)]) {
    c.fill([24, 26, 32]);
    let unit = (c.h as f64 / 270.0).max(1.0);
    let band = (unit * 14.0) as usize;
    let n = panels.len().max(1);
    let gap = (unit * 4.0) as usize;
    let side = ((c.w - gap * (n + 1)) / n).min(c.h.saturating_sub(2 * band));
    let left = (c.w - n * side - (n - 1) * gap) / 2;
    let top = (c.h - side) / 2;
    c.text(title, c.w / 2, top - band / 2, unit * 1.1, [255, 255, 255]);
    for (k, (label, px)) in panels.iter().enumerate() {
        let x = left + k * (side + gap);
        match px {
            Some(px) => c.picture(px, x, top, side),
            None => c.text("NO PICTURE", x + side / 2, top + side / 2, unit, [240, 90, 80]),
        }
        c.text(label, x + side / 2, top + side + band / 2, unit * 0.9, [255, 210, 120]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_chosen_by_its_name_or_its_effect() {
        let n = |s: &str| chosen(Some(s.into())).map(|v| v.iter().map(|s| s.name).collect::<Vec<_>>());
        assert_eq!(n("pbr").unwrap(), ["pbr_h", "pbr_m"]);
        assert_eq!(n("pbr_m,fog_h").unwrap(), ["pbr_m", "fog_h"]);
        assert!(n("pb").is_err());
        assert_eq!(chosen(None).unwrap().len(), all().count());
    }

    #[test]
    fn the_screen_shows_every_panel_and_its_words() {
        for (w, h) in [(1920, 1080), (1280, 720), (720, 480), (3840, 2160)] {
            let mut px = vec![0u32; w * h];
            let mut c = kms::Canvas { w, h, stride: w, px: &mut px };
            let red = [200u8, 0, 0].repeat(SIZE * SIZE);
            compose(&mut c, "pbr_h", &[("A".into(), Some(red.clone())), ("B".into(), None), ("D".into(), Some(red))]);
            let count = |v: u32| px.iter().filter(|p| **p == v).count();
            assert!(count(0x00c8_0000) > 2 * (h / 4) * (h / 4), "{w}x{h}");
            assert!(count(0x00ff_ffff) > 50 && count(0x00f0_5a50) > 50, "{w}x{h}");
        }
    }
}
