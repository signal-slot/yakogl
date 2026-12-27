// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_deqp: dEQP-GLES2 or dEQP-GLES3 on the Mali-G31 of the Orange Pi Zero 2W under Linux,
//! through YakoGL's `gpu-mali` backend on the arch-7 path and the panfrost
//! development OSAL ([`yakogl_mali_panfrost::osal`]), as the NanoPC-T6 runs
//! it over panthor (tools/cts/mali-deqp-run.sh with tools/mali/panthor-gles's
//! pair): the same dEQP (VK-GL-CTS commit, platform port, mustpass list,
//! pbuffer surface of 256x256, arguments), the same refusal instrument
//! ([`yakogl_mali_panfrost::instrument`], panthor-gles's own file) and the
//! T6 results' words. One static program for a board with no tool chain:
//! dEQP is linked in (deqp-build.sh, build.rs), not loaded.
//!
//! A program holds one dEQP module (deqp-build.sh `--module`): `gles2` with a
//! library that reports ES 2.0 (`--features report-es2`), `gles3` with one
//! that reports ES 3.0 (without it). The module gives the data directory
//! (`gles2/` or `gles3/` under `--data`) and the default case list
//! (`gles2-mustpass.txt` or `gles3-mustpass.txt` beside the program).
//!
//! Usage (README.md, "pf_deqp"):
//!
//! ```text
//! pf_deqp [--mock] [--module gles2|gles3] --results FILE [--cases FILE] [--filter PATTERN]... [--data DIR]
//!         [--timeout S] [--batch N] [--max-wedged N] [--surface N] [--rerun-lost] [--keep-qpa]
//! pf_deqp --summary FILE [--list STATUS]
//! pf_deqp [--mock] --deqp <dEQP arguments>      (the child)
//! ```
//!
//! The runner (the parent) runs dEQP in children of its own (`--deqp`), each
//! over the next `--batch` cases not run yet, one child at a time. A child
//! prints a line as each case starts and one as it ends (the test log's
//! `qpTestLog_startCase` and `qpTestLog_endCase`, wrapped at the link), with
//! the case's dEQP status and the instrument's counts over that case alone:
//! draws and shaders the library refused and the first refusal by name,
//! GPU work the library lost, and the jobs of completed kicks whose header
//! does not read DONE (the OSAL's read-back, as `pf_gltest`'s `job_faults`:
//! panfrost reports a job fault in the kernel log only). Before a case's end
//! line the child calls glFinish, so the kicks of a case are read back as
//! that case's.
//!
//! The parent appends one line per case to the results file and syncs it
//! (a board that resets keeps every line written), in the T6's
//! `results.tsv` columns and words with the instrument's after them:
//!
//! ```text
//! case  status  detail  draws_refused  shaders_refused  work_lost  job_faults  refusal  seconds
//! ```
//!
//! - `status` is dEQP's (`Pass`, `Fail`, `NotSupported`, `QualityWarning`,
//!   `CompatibilityWarning`, `ResourceError`, `InternalError`, `Crash`,
//!   `Timeout`, ...), `Fault` when the case lost work or a job of it
//!   faulted (dEQP's own status is then in the detail), `JobTimeout` when
//!   its only bad jobs did not end and hold no fault (the kernel stopped
//!   them at its job timeout, `osal::JobHealth`), or `Lost` with the
//!   T6's reasons as the detail: `chunk-crash` (the child died inside the
//!   case), `chunk-hang` (no end within `--timeout`: the child is killed
//!   with its process group), `not-run` (a child that ended normally never
//!   began it: dEQP does not know the name), `board-lost` (the case was
//!   running when the board went down: found on the next start, by the boot
//!   id).
//! - `refusal`: the case's first refusal (`draw: ...`, `compile: ...`,
//!   `link: ...`, whole), `-` when none.
//!
//! Resuming: the results file is read first and every case with a line is
//! skipped (with `--rerun-lost`, a `Lost` one is run again; the last line of
//! a case is its result). The case a child was running is kept in
//! `FILE.inflight` with the boot id; found there with no result line after a
//! reboot it becomes `Lost board-lost`, after the runner alone was stopped
//! (same boot) it runs again.
//!
//! `FILE.run` gets a record of each start (`build=`, `boot_id=`, `kernel=`,
//! `mock=1` for a `--mock` run) and of the GPU the children report (`gpu=`:
//! the OSAL's line, driver version and GPU_ID words), appended: what
//! tools/cts/pf-deqp-slice.py names a result by. It holds no date: the board
//! has no RTC.
//!
//! A child's whole output (dEQP's lines, the library's, the instrument's) is
//! kept in `FILE.d/p<N>.log`, its test log in `FILE.d/p<N>.qpa` when one of
//! its cases did not pass (or always, `--keep-qpa`). After `--max-wedged`
//! (3) consecutive cases after which the GPU finished no work (`Lost` crash
//! or hang; `Fault` or `JobTimeout` with no kick DONE after its first bad
//! job, `Run::note`), or a child that cannot be reaped after SIGKILL, the
//! run stops: more work on a wedged GPU only deepens the wedge. Exit status: 0 when every selected case has a
//! line, 1 when the run stopped, 2 on a usage error.
//!
//! `--mock` runs the children on the G31 mock OSAL instead
//! ([`yakogl_mali_panfrost::mock_g31`]): no GPU runs the kicks, so dEQP's
//! verdicts on pixels mean nothing; what such a run tells is which cases the
//! GL path builds and why the others are refused, and it runs on any host.
//! The hook `PF_DEQP_CHILD` names a stand-in for the `--deqp` child: Mesa's
//! own dEQP on the board (mesa-deqp-child.sh) or a test's; `FILE.run` then
//! says `child=<its name>`.

use std::collections::{BTreeMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The child's lines the parent reads.
const START: &str = "pf_deqp: case-start ";
const END: &str = "pf_deqp: case-end\t";
/// The OSAL's identity line starts so (osal.rs `o_init`).
const IDENTITY: &str = "yakogl-mali-panfrost: ";
/// The results file's first line.
const HEADER: &str = "case\tstatus\tdetail\tdraws_refused\tshaders_refused\twork_lost\tjob_faults\trefusal\tseconds";
/// dEQP's last word when it gave up on its list after a case whose clean-up
/// failed (tcuTestSessionExecutor.cpp: a GL error left in a deinit): the
/// cases after it were not begun, and it may know every one.
const ABORTED: &str = "Test run was ABORTED!";
const CHILD_EXE_ENV: &str = "PF_DEQP_CHILD";

/// A dEQP module: what differs between dEQP-GLES2 and dEQP-GLES3 here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Module {
    /// Its data directory, and the start of its case list's file name.
    name: &'static str,
    /// dEQP's own name of it.
    title: &'static str,
    /// Whether the library it runs on reports ES 2.0 (`report-es2`): a
    /// context of dEQP-GLES3 needs 3.0, and dEQP-GLES2's results are of a
    /// library that reports 2.0.
    es2: bool,
}

const MODULES: [Module; 2] = [
    Module { name: "gles2", title: "dEQP-GLES2", es2: true },
    Module { name: "gles3", title: "dEQP-GLES3", es2: false },
];

fn module(name: &str) -> Option<Module> {
    MODULES.into_iter().find(|m| m.name == name)
}

/// The module linked in (deqp-build.sh's `module` file, build.rs).
fn linked_module() -> Option<Module> {
    option_env!("PF_DEQP_MODULE").and_then(module)
}

/// Why this build cannot run `m`, when it cannot.
fn module_refusal(m: Module, linked: Option<Module>, report_es2: bool) -> Option<String> {
    if let Some(l) = linked.filter(|l| *l != m) {
        return Some(format!("{} is linked in, not {} (deqp-build.sh --module {})", l.title, m.title, m.name));
    }
    if m.es2 != report_es2 {
        let (is, how) = if report_es2 { ("2.0", "without") } else { ("3.0", "with") };
        return Some(format!(
            "this build's library reports ES {is}: build {how} --features report-es2 for {}",
            m.title
        ));
    }
    None
}

/// A field of a tab-separated line: one line, no tab, `-` when empty.
fn tsv(s: &str) -> String {
    let s = yakogl_mali_panfrost::instrument::one_line(s);
    if s.is_empty() {
        "-".into()
    } else {
        s
    }
}

/* ======================================================================== */
/* the child: dEQP with the OSAL and the instrument                         */
/* ======================================================================== */

#[cfg(pf_deqp_linked)]
mod child {
    use super::{linked_module, module_refusal, tsv, END, START};
    use std::ffi::{c_char, c_int, CStr, CString};
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use yakogl::osal::OsalOps;
    use yakogl_mali_panfrost::{instrument, mock_g31, osal};

    #[repr(C)]
    pub struct QpTestLog {
        _opaque: [u8; 0],
    }

    // tcuMain.cpp's main, compiled as `int pf_deqp_main(int, char **)`
    // (deqp-build.sh: -Dmain=pf_deqp_main), a C++ function by that name, so
    // its symbol is the Itanium C++ ABI's name for it (x86-64 and AArch64
    // alike); and the package entry, linked whole (a static constructor
    // registers the package).
    #[link(name = "pf_deqp_main", kind = "static", modifiers = "+whole-archive,-bundle")]
    extern "C" {
        #[link_name = "_Z12pf_deqp_mainiPPc"]
        fn pf_deqp_main(argc: c_int, argv: *mut *mut c_char) -> c_int;
    }

    // The rest of dEQP; the three test log calls behind build.rs's --wrap.
    #[link(name = "pf_deqp", kind = "static", modifiers = "-bundle")]
    extern "C" {
        fn __real_qpTestLog_startCase(
            log: *mut QpTestLog,
            path: *const c_char,
            ty: c_int,
            source: *const c_char,
        ) -> bool;
        fn __real_qpTestLog_endCase(log: *mut QpTestLog, result: c_int, desc: *const c_char) -> bool;
        fn __real_qpTestLog_terminateCase(log: *mut QpTestLog, result: c_int) -> bool;
        fn qpGetTestResultName(result: c_int) -> *const c_char;
        static mut stdout: *mut libc::FILE;
    }

    // dEQP is C++: its library, static in a static program (crt-static: the
    // board's), where the C library and libgcc_eh std links come after it.
    #[cfg_attr(target_feature = "crt-static", link(name = "stdc++", kind = "static", modifiers = "-bundle"))]
    #[cfg_attr(not(target_feature = "crt-static"), link(name = "stdc++"))]
    extern "C" {}

    static MOCK: AtomicBool = AtomicBool::new(false);

    /// The counts when the running case started.
    struct Base {
        path: String,
        refused: u32,
        shaders: u32,
        lost: u32,
        faults: u32,
        stopped: u32,
        last_done: i64,
    }

    static BASE: Mutex<Option<Base>> = Mutex::new(None);

    /// What the completed kicks' Job Headers said (the mock has no GPU to
    /// fault).
    fn faults() -> osal::JobHealth {
        if MOCK.load(Ordering::Relaxed) {
            return osal::JobHealth::default();
        }
        osal::faults().unwrap_or_default()
    }

    fn cstr(p: *const c_char) -> String {
        if p.is_null() {
            return String::new();
        }
        // SAFETY: dEQP passes NUL-terminated strings.
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }

    /// # Safety
    ///
    /// dEQP's test log call, with its arguments.
    #[no_mangle]
    pub unsafe extern "C" fn __wrap_qpTestLog_startCase(
        log: *mut QpTestLog,
        path: *const c_char,
        ty: c_int,
        source: *const c_char,
    ) -> bool {
        let p = cstr(path);
        let _ = instrument::take_first();
        if !MOCK.load(Ordering::Relaxed) {
            osal::mark();
        }
        let h = faults();
        let base = Base {
            path: p.clone(),
            refused: yakogl::backend::yakogl_draws_refused(),
            shaders: instrument::SHADERS_REFUSED.load(Ordering::Relaxed),
            lost: yakogl::backend::yakogl_gpu_work_lost(),
            faults: h.bad(),
            stopped: h.stopped,
            last_done: h.last_done,
        };
        *BASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(base);
        println!("{START}{p}");
        // SAFETY: the caller's arguments, to the call they were meant for.
        unsafe { __real_qpTestLog_startCase(log, path, ty, source) }
    }

    /// # Safety
    ///
    /// As above.
    #[no_mangle]
    pub unsafe extern "C" fn __wrap_qpTestLog_endCase(log: *mut QpTestLog, result: c_int, desc: *const c_char) -> bool {
        end_line(result, &cstr(desc));
        // SAFETY: as above.
        unsafe { __real_qpTestLog_endCase(log, result, desc) }
    }

    /// # Safety
    ///
    /// As above.
    #[no_mangle]
    pub unsafe extern "C" fn __wrap_qpTestLog_terminateCase(log: *mut QpTestLog, result: c_int) -> bool {
        end_line(result, "terminated by dEQP");
        // SAFETY: as above.
        unsafe { __real_qpTestLog_terminateCase(log, result) }
    }

    /// The case's end line: its counts since its start.
    fn end_line(result: c_int, desc: &str) {
        if !MOCK.load(Ordering::Relaxed) {
            /* the case's kicks complete, so their jobs are read back now */
            // SAFETY: a GL call on dEQP's thread; without a current context
            // the library does nothing.
            unsafe { yakogl::gl::state::glFinish() };
        }
        let Some(b) = BASE.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        let refused = yakogl::backend::yakogl_draws_refused().wrapping_sub(b.refused);
        let shaders = instrument::SHADERS_REFUSED.load(Ordering::Relaxed).wrapping_sub(b.shaders);
        let lost = yakogl::backend::yakogl_gpu_work_lost().wrapping_sub(b.lost);
        let h = faults();
        let jf = h.bad().wrapping_sub(b.faults);
        let stopped = h.stopped.wrapping_sub(b.stopped);
        let first_fault = if jf > 0 && b.faults == 0 { h.first.clone().unwrap_or_default() } else { String::new() };
        /* whether the GPU finished a kick DONE after the case's first bad
         * one, and in the case at all ([`Row::recovered`], [`Row::alive`]) */
        let recovered = u8::from(h.recovered());
        let alive = u8::from(h.last_done > b.last_done);
        let backend = yakogl::mali::backend::first_refusal();
        let refusal = match instrument::take_first() {
            Some(r) => instrument::refusal_name(&r, backend),
            /* the library logs the first refused draw of a process only */
            None if refused > 0 => format!(
                "draw: {} [the process's first refused draw; this case's own reason is not logged]",
                backend.unwrap_or("(no reason kept)")
            ),
            None => String::new(),
        };
        // SAFETY: dEQP's table of names, for any result value.
        let status = cstr(unsafe { qpGetTestResultName(result) });
        println!(
            "{END}{}\t{}\t{}\t{refused}\t{shaders}\t{lost}\t{jf}\t{}\t{}\t{stopped}\t{recovered}\t{alive}",
            b.path,
            tsv(&status),
            tsv(desc),
            tsv(&refusal),
            tsv(&first_fault)
        );
    }

    /* The table the library's OSAL pointer is moved to: a bitwise copy of
     * the panfrost (or mock) table with its log wrapped. */
    static mut OSAL_OUT: core::mem::MaybeUninit<OsalOps> = core::mem::MaybeUninit::uninit();

    pub fn run(mock: bool, args: &[String]) -> ExitCode {
        // SAFETY: C stdio's stdout, line-buffered before anything is written,
        // so dEQP's lines and ours reach the pipe in the order they are made.
        unsafe { libc::setvbuf(stdout, core::ptr::null_mut(), libc::_IOLBF, 0) };
        println!("pf_deqp: build {}", yakogl_mali_panfrost::BUILD);
        let Some(module) = linked_module() else {
            println!("pf_deqp: no module name in PF_DEQP_LIB (tools/mali/panfrost/deqp-build.sh writes it)");
            return ExitCode::from(2);
        };
        if let Some(why) = module_refusal(module, Some(module), yakogl::REPORT_ES2) {
            println!("pf_deqp: {why}");
            return ExitCode::from(2);
        }
        MOCK.store(mock, Ordering::Relaxed);
        if mock {
            println!("pf_deqp: on the G31 mock OSAL (no GPU: dEQP's pixel verdicts mean nothing)");
        }
        // SAFETY: single-threaded, before dEQP's first EGL or GL call; the
        // copy is of a live static table, made before it is published.
        unsafe {
            let o = (&raw mut OSAL_OUT).cast::<OsalOps>();
            core::ptr::copy_nonoverlapping(if mock { &mock_g31::OPS } else { &osal::OPS }, o, 1);
            instrument::install_log(&mut *o);
            yakogl::osal::osal_set_ops(o);
            instrument::install_backend();
            instrument::install_shaderc();
        }
        let argv: Vec<CString> = std::iter::once(format!("deqp-{}", module.name))
            .chain(args.iter().cloned())
            .map(|a| CString::new(a).unwrap_or_default())
            .collect();
        let mut ptrs: Vec<*mut c_char> = argv.iter().map(|a| a.as_ptr().cast_mut()).collect();
        ptrs.push(core::ptr::null_mut());
        // SAFETY: argv as C's main takes it, alive across the call.
        let rc = unsafe { pf_deqp_main((ptrs.len() - 1) as c_int, ptrs.as_mut_ptr()) };
        // SAFETY: flush C's buffered output before the process ends.
        unsafe { libc::fflush(core::ptr::null_mut()) };
        println!("pf_deqp: dEQP returned {rc}");
        println!(
            "pf_deqp: the compiler's scratch peak {} of {} bytes",
            yakogl::shaderc::online::store::scratch_peak(),
            yakogl::shaderc::online::store::scratch_size()
        );
        ExitCode::from(rc.clamp(0, 255) as u8)
    }
}

#[cfg(not(pf_deqp_linked))]
mod child {
    use std::process::ExitCode;

    pub fn run(_mock: bool, _args: &[String]) -> ExitCode {
        println!("pf_deqp: build {}", yakogl_mali_panfrost::BUILD);
        println!("pf_deqp: built without dEQP (PF_DEQP_LIB unset at the build: tools/mali/panfrost/deqp-build.sh)");
        ExitCode::from(2)
    }
}

/* ======================================================================== */
/* the results file                                                         */
/* ======================================================================== */

/// One case's line.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    case: String,
    status: String,
    detail: String,
    refused: u32,
    shaders: u32,
    lost: u32,
    faults: u32,
    refusal: String,
    seconds: f64,
    /// The child's word that the GPU finished a kick whose jobs all read
    /// DONE after the case's first faulted or stopped job (or that it had
    /// none): the GPU works again. Not in the results file; a row read
    /// back from it says false.
    recovered: bool,
    /// The child's word that the GPU finished a kick whose jobs all read
    /// DONE during the case (before or after its bad ones). Not in the
    /// results file.
    alive: bool,
}

impl Row {
    fn lost(case: &str, why: &str) -> Row {
        Row { case: case.into(), status: "Lost".into(), detail: why.into(), refusal: "-".into(), ..Row::default() }
    }

    fn line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}",
            self.case,
            tsv(&self.status),
            tsv(&self.detail),
            self.refused,
            self.shaders,
            self.lost,
            self.faults,
            tsv(&self.refusal),
            self.seconds
        )
    }

    fn parse(line: &str) -> Option<Row> {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 3 || f[0] == "case" || f[0].starts_with('#') {
            return None;
        }
        let n = |i: usize| f.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
        Some(Row {
            case: f[0].into(),
            status: f[1].into(),
            detail: f[2].into(),
            refused: n(3),
            shaders: n(4),
            lost: n(5),
            faults: n(6),
            refusal: f.get(7).unwrap_or(&"-").to_string(),
            seconds: f.get(8).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            ..Row::default()
        })
    }
}

/// The child's end line as a row: `Fault` when the case lost work or a job
/// of it faulted (its header holds a fault), `JobTimeout` when its only bad
/// jobs are stopped ones (not DONE and no fault: the kernel stopped them at
/// its job timeout, `osal::JobHealth`), else
/// dEQP's status. The end line's fields after the first bad job (the
/// stopped jobs, [`Row::recovered`], [`Row::alive`]) are optional: without
/// them every bad job is a faulted one and the GPU finished nothing.
fn row_of_end(rest: &str, seconds: f64) -> Option<Row> {
    let f: Vec<&str> = rest.split('\t').collect();
    if f.len() < 9 {
        return None;
    }
    let num = |i: usize| f[i].parse::<u32>().ok();
    let (refused, shaders, lost, faults) = (num(3)?, num(4)?, num(5)?, num(6)?);
    let stopped = f.get(9).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0).min(faults);
    let recovered = f.get(10) == Some(&"1");
    let alive = f.get(11) == Some(&"1");
    let first = if f[8] == "-" { String::new() } else { format!("; {}", f[8]) };
    let (status, detail) = if lost > 0 || faults > stopped {
        let also = if stopped > 0 { format!(", stopped jobs {stopped}") } else { String::new() };
        (
            "Fault".to_string(),
            format!("work lost {lost}, faulted jobs {}{also}; dEQP {}: {}{first}", faults - stopped, f[1], f[2]),
        )
    } else if stopped > 0 {
        let after = if recovered { "and finished later work" } else { "and finished no later work of the case" };
        (
            "JobTimeout".to_string(),
            format!(
                "stopped jobs {stopped} (never ended: the kernel's job timeout, `gpu sched timeout` in dmesg), {after}; dEQP {}: {}{first}",
                f[1], f[2]
            ),
        )
    } else {
        (f[1].to_string(), f[2].to_string())
    };
    Some(Row {
        case: f[0].into(),
        status,
        detail,
        refused,
        shaders,
        lost,
        faults,
        refusal: f[7].into(),
        seconds,
        recovered,
        alive,
    })
}

/// Every case's last line.
fn read_results(path: &Path) -> BTreeMap<String, Row> {
    let mut m = BTreeMap::new();
    if let Ok(f) = File::open(path) {
        for l in BufReader::new(f).lines().map_while(Result::ok) {
            if let Some(r) = Row::parse(&l) {
                m.insert(r.case.clone(), r);
            }
        }
    }
    m
}

/// The results file, appended to and synced line by line.
struct Results {
    f: File,
}

impl Results {
    fn open(path: &Path) -> std::io::Result<Results> {
        let fresh = std::fs::metadata(path).map(|m| m.len() == 0).unwrap_or(true);
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        if fresh {
            writeln!(f, "{HEADER}")?;
            f.sync_data()?;
        }
        Ok(Results { f })
    }

    fn put(&mut self, r: &Row) {
        let what = r.line();
        println!("pf_deqp: {} {} {}", r.case, r.status, if r.detail == "-" { "" } else { &r.detail });
        if writeln!(self.f, "{what}").and_then(|_| self.f.sync_data()).is_err() {
            println!("pf_deqp: could not write the results file: the line was {what}");
        }
    }
}

/* ======================================================================== */
/* case lists                                                               */
/* ======================================================================== */

/// `*` matches any run of characters (dots too); everything else itself.
fn glob(pat: &str, s: &str) -> bool {
    let (p, s) = (pat.as_bytes(), s.as_bytes());
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && p[pi] != b'*' && p[pi] == s[si] {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// The case list: one name a line, `#` lines and blank lines skipped, kept
/// in order; with filters, the names one of them matches.
fn read_cases(path: &Path, filters: &[String]) -> std::io::Result<Vec<String>> {
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| filters.is_empty() || filters.iter().any(|f| glob(f, l)))
        .map(String::from)
        .collect())
}

fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map(|s| s.trim().to_string()).unwrap_or_default()
}

/* ======================================================================== */
/* the runner                                                               */
/* ======================================================================== */

struct Opts {
    mock: bool,
    results: PathBuf,
    cases: PathBuf,
    filters: Vec<String>,
    data: PathBuf,
    timeout: Duration,
    batch: usize,
    max_wedged: usize,
    surface: u32,
    rerun_lost: bool,
    keep_qpa: bool,
}

/// How long a killed child may take to be reaped (a child stuck in the
/// kernel cannot die: past this no other child may start), and how long the
/// output pipe may stay open with nothing in it after the child is gone.
/// Lines still in it are read however long that takes: each case's start
/// syncs the in-flight file, so on a slow disk the child can end many cases
/// ahead of the reader.
const REAP_GRACE: Duration = Duration::from_secs(5);
const PIPE_GRACE: Duration = Duration::from_secs(4);

/// SIGKILL to a child's whole process group (it leads one), then reap it
/// within [`REAP_GRACE`]; false when it could not be reaped.
fn kill_and_reap(ch: &mut std::process::Child) -> bool {
    // SAFETY: kill(2) of our own child's group.
    unsafe { libc::kill(-(ch.id() as libc::pid_t), libc::SIGKILL) };
    let _ = ch.kill();
    let t = Instant::now();
    loop {
        match ch.try_wait() {
            Ok(Some(_)) => return true,
            Ok(None) if t.elapsed() < REAP_GRACE => std::thread::sleep(Duration::from_millis(20)),
            _ => return false,
        }
    }
}

/// One line to the kernel log when we may write it: the board's dmesg then
/// says which child ran when a kernel line came.
fn kmsg(line: &str) {
    if let Ok(mut f) = OpenOptions::new().write(true).open("/dev/kmsg") {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Append `key=value` lines to the run record and sync them.
fn record(path: &Path, lines: &[String]) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let r = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|_| f.sync_data()));
    if let Err(e) = r {
        println!("pf_deqp: could not write {}: {e}", path.display());
    }
}

/// The identity line without the render node's path: "panfrost 1.4.0, gpu_id ...".
fn identity(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(IDENTITY)?.split_once(' ')?.1;
    rest.contains(", gpu_id ").then_some(rest)
}

/// A run: the options, the files and the count of consecutive bad cases.
struct Run<'a> {
    o: &'a Opts,
    exe: PathBuf,
    work: PathBuf,
    res: Results,
    inflight: PathBuf,
    boot: String,
    seq: usize,
    wedged: usize,
    /// `FILE.run`, and whether this start wrote its `gpu=` line.
    record: PathBuf,
    gpu_recorded: bool,
}

impl Run<'_> {
    /// Write a case's line; the reason to stop, when it is the last of
    /// `--max-wedged` in a row after which the GPU may be wedged.
    ///
    /// What counts is evidence about the GPU, not the case's verdict: a
    /// child that died or hung inside the case (`Lost` `chunk-crash`,
    /// `chunk-hang`), or a `Fault` or `JobTimeout` case after whose first
    /// bad job the GPU finished no kick DONE ([`Row::recovered`]). A kick
    /// the GPU finished DONE in a case ([`Row::alive`]) shows a GPU that
    /// runs and ends the streak before that case's own bad work is
    /// counted; so does a case with no bad job. A job the kernel stopped
    /// at its timeout is followed by a GPU reset, and dEQP-GLES2
    /// flush_finish.* asks for frames longer than that timeout on purpose
    /// (docs/notes/mali-arch7-backend.md section 9): such cases count only
    /// when the GPU finished nothing in them.
    fn note(&mut self, r: &Row) -> Option<String> {
        let gone = r.status == "Lost" && (r.detail.starts_with("chunk-crash") || r.detail.starts_with("chunk-hang"));
        let bad = matches!(r.status.as_str(), "Fault" | "JobTimeout");
        self.res.put(r);
        if !gone && (!bad || r.alive) {
            self.wedged = 0;
        }
        if gone || (bad && !r.recovered) {
            self.wedged += 1;
        }
        (self.wedged >= self.o.max_wedged).then(|| {
            format!(
                "{} consecutive cases after which the GPU finished no work (a Lost crash or hang, or a Fault or JobTimeout with no kick DONE after it; --max-wedged {}): the GPU queue may be wedged",
                self.wedged, self.o.max_wedged
            )
        })
    }

    fn set_inflight(&self, case: &str) {
        if let Ok(mut f) = File::create(&self.inflight) {
            let _ = writeln!(f, "{case}\t{}", self.boot);
            let _ = f.sync_data();
        }
    }

    /// One child over `batch`: the cases of it that got a line, and the
    /// reason to stop the run, if any.
    fn child(&mut self, batch: &[String]) -> std::io::Result<(HashSet<String>, Option<String>)> {
        use std::os::fd::{FromRawFd, OwnedFd};
        use std::os::unix::process::CommandExt;

        let o = self.o;
        let seq = self.seq;
        self.seq += 1;
        let list = self.work.join(format!("p{seq}.cases"));
        let qpa = self.work.join(format!("p{seq}.qpa"));
        std::fs::write(&list, batch.iter().map(|c| format!("{c}\n")).collect::<String>())?;
        let mut log = std::io::BufWriter::new(File::create(self.work.join(format!("p{seq}.log")))?);

        /* stdout and stderr on one pipe: the lines in the order made */
        let mut fds = [0; 2];
        // SAFETY: pipe2 fills two fds, each then owned once.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: fresh fds from pipe2.
        let (r, w) = unsafe { (File::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
        let w2 = w.try_clone()?;
        let s = o.surface;
        let mut cmd = Command::new(&self.exe);
        cmd.args(o.mock.then_some("--mock"))
            .arg("--deqp")
            .arg(format!("--deqp-caselist-file={}", list.display()))
            .arg(format!("--deqp-log-filename={}", qpa.display()))
            .arg(format!("--deqp-archive-dir={}", o.data.display()))
            .arg("--deqp-surface-type=pbuffer")
            .arg(format!("--deqp-surface-width={s}"))
            .arg(format!("--deqp-surface-height={s}"))
            .args(["--deqp-log-images=disable", "--deqp-log-shader-sources=enable"])
            .stdin(Stdio::null())
            .stdout(Stdio::from(w))
            .stderr(Stdio::from(w2))
            .process_group(0);
        if !o.mock {
            kmsg(&format!("yakogl-run-start pf_deqp p{seq} {}\n", batch[0]));
        }
        println!("pf_deqp: child p{seq}: {} case(s) from {}", batch.len(), batch[0]);
        let spawned = cmd.spawn();
        drop(cmd); /* the parent's copies of the pipe's write end */
        let mut ch = spawned?;

        let (tx, rx) = mpsc::channel::<Option<String>>();
        std::thread::spawn(move || {
            let mut rd = BufReader::new(r);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match rd.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let l = String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']).to_string();
                        if tx.send(Some(l)).is_err() {
                            return;
                        }
                    }
                }
            }
            let _ = tx.send(None);
        });

        let in_batch: HashSet<&str> = batch.iter().map(String::as_str).collect();
        let mut done: HashSet<String> = HashSet::new();
        let (mut cur, mut begun, mut all_pass) = (None::<(String, Instant)>, 0usize, true);
        let (mut status, mut gone_at, mut eof) = (None, None::<Instant>, false);
        let (mut hung, mut killed, mut unreaped, mut stop) = (false, false, false, None);
        let mut aborted = false;
        let mut last = Instant::now();
        loop {
            let mut quiet = false;
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Some(l)) => {
                    let _ = writeln!(log, "{l}");
                    if let Some(g) = identity(&l).filter(|_| !self.gpu_recorded) {
                        self.gpu_recorded = true;
                        record(&self.record, &[format!("gpu={g}")]);
                    }
                    aborted |= l == ABORTED;
                    if let Some(p) = l.strip_prefix(START) {
                        self.set_inflight(p);
                        cur = Some((p.to_string(), Instant::now()));
                        begun += 1;
                        last = Instant::now();
                    } else if let Some(e) = l.strip_prefix(END) {
                        let secs = cur.take().map_or(0.0, |c| c.1.elapsed().as_secs_f64());
                        last = Instant::now();
                        match row_of_end(e, secs) {
                            /* the child is being stopped: a case it ended
                             * after the stop gets no line (it runs again
                             * in the next run), as one it never began */
                            Some(_) if stop.is_some() => {}
                            Some(r) if in_batch.contains(r.case.as_str()) && !done.contains(&r.case) => {
                                all_pass &= r.status == "Pass";
                                done.insert(r.case.clone());
                                if let Some(why) = self.note(&r) {
                                    stop = Some(why);
                                }
                            }
                            _ => println!("pf_deqp: child p{seq}: an end line not of its batch: {e}"),
                        }
                        if stop.is_some() && !killed {
                            killed = true;
                            unreaped = !kill_and_reap(&mut ch);
                        }
                    }
                }
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => eof = true,
                Err(mpsc::RecvTimeoutError::Timeout) => quiet = true,
            }
            if status.is_none() {
                if let Ok(Some(st)) = ch.try_wait() {
                    status = Some(st);
                    gone_at = Some(Instant::now());
                }
            }
            if unreaped || (eof && (status.is_some() || killed)) {
                break;
            }
            if status.is_none() && !killed && last.elapsed() >= o.timeout {
                hung = true;
                killed = true;
                unreaped = !kill_and_reap(&mut ch);
                gone_at = Some(Instant::now());
                if unreaped {
                    break;
                }
            }
            if quiet && gone_at.is_some_and(|t| t.max(last).elapsed() >= PIPE_GRACE) {
                println!(
                    "pf_deqp: child p{seq}: its output stayed open past it (a straggler left its group); abandoned"
                );
                break;
            }
        }
        let _ = log.flush();
        if !o.mock {
            kmsg(&format!("yakogl-run-end pf_deqp p{seq}\n"));
        }
        let st = status.map_or_else(|| "killed".to_string(), |s| s.to_string());
        let mut lost = Vec::new();
        if hung {
            match cur.take() {
                Some((p, _)) => lost.push((p, format!("chunk-hang: no end within {} s", o.timeout.as_secs()))),
                None if begun == 0 => lost.push((
                    batch[0].clone(),
                    format!("chunk-hang: the child began no case within {} s", o.timeout.as_secs()),
                )),
                None => println!(
                    "pf_deqp: child p{seq}: no line for {} s after its last case (no case to blame); killed",
                    o.timeout.as_secs()
                ),
            }
        } else if !killed {
            /* dEQP's main returns EXIT_FAILURE when a case failed: 0 and 1
             * are both a normal end (mali-deqp-run.sh reads them so too) */
            let ok = status.and_then(|s| s.code()).is_some_and(|c| c == 0 || c == 1);
            match cur.take() {
                Some((p, _)) => lost.push((p, format!("chunk-crash: the child ended inside the case ({st})"))),
                None if begun == 0 && ok => {
                    /* dEQP ended normally and began none of them: it does not know them */
                    lost.extend(batch.iter().map(|c| (c.clone(), "not-run: dEQP began no case of its list".into())));
                }
                None if begun == 0 => {
                    lost.push((batch[0].clone(), format!("chunk-crash: the child began no case ({st})")))
                }
                None if ok && !aborted => lost.extend(
                    batch
                        .iter()
                        .filter(|c| !done.contains(*c))
                        .map(|c| (c.clone(), "not-run: dEQP ended without beginning it".into())),
                ),
                None if done.len() < batch.len() => {
                    println!(
                        "pf_deqp: child p{seq}: ended between cases ({st}{}); the rest goes to the next child",
                        if aborted { ", dEQP aborted its list" } else { "" }
                    )
                }
                None => {}
            }
        }
        for (case, why) in lost {
            if done.insert(case.clone()) {
                all_pass = false;
                if let Some(w) = self.note(&Row::lost(&case, &why)) {
                    stop.get_or_insert(w);
                }
            }
        }
        if unreaped {
            stop = Some(format!("child p{seq} could not be reaped after SIGKILL: it may still hold the GPU"));
        }
        if all_pass && !o.keep_qpa {
            let _ = std::fs::remove_file(&qpa);
        }
        Ok((done, stop))
    }
}

/* ======================================================================== */
/* the summary                                                              */
/* ======================================================================== */

fn summary(path: &Path, list: Option<&str>) -> ExitCode {
    let rows = read_results(path);
    if let Some(st) = list {
        for r in rows.values().filter(|r| r.status == st) {
            println!("{}\t{}\t{}", r.case, r.detail, r.refusal);
        }
        return ExitCode::SUCCESS;
    }
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    for r in rows.values() {
        *tally.entry(r.status.as_str()).or_default() += 1;
    }
    println!("pf_deqp: summary of {}: {} case(s)", path.display(), rows.len());
    let mut t: Vec<_> = tally.into_iter().collect();
    t.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (s, n) in &t {
        println!("{n:7}  {s}");
    }
    let bad: Vec<&Row> = rows
        .values()
        .filter(|r| {
            matches!(r.status.as_str(), "Fault" | "JobTimeout" | "Lost" | "Crash" | "Timeout" | "InternalError")
        })
        .collect();
    if !bad.is_empty() {
        println!("pf_deqp: Fault, JobTimeout, Lost, Crash, Timeout and InternalError cases:");
        for r in bad {
            println!("  {}\t{}\t{}", r.case, r.status, r.detail);
        }
    }
    let mut hist: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for r in rows.values().filter(|r| r.refusal != "-") {
        hist.entry(r.refusal.as_str()).or_default().push(r.case.as_str());
    }
    let refused: usize = hist.values().map(Vec::len).sum();
    println!("pf_deqp: refusal histogram ({refused} case(s) with a refusal, {} string(s)):", hist.len());
    let mut h: Vec<_> = hist.into_iter().collect();
    h.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    for (s, cs) in h {
        println!("{:7}  {s}  (e.g. {})", cs.len(), cs[0]);
    }
    let secs: f64 = rows.values().map(|r| r.seconds).sum();
    println!("pf_deqp: {:.0} s in cases", secs);
    ExitCode::SUCCESS
}

/* ======================================================================== */
/* main                                                                     */
/* ======================================================================== */

const USAGE: &str = "usage: pf_deqp [--mock] [--module gles2|gles3] --results FILE [--cases FILE] [--filter PATTERN]...
               [--data DIR] [--timeout S] [--batch N] [--max-wedged N] [--surface N] [--rerun-lost] [--keep-qpa]
       pf_deqp --summary FILE [--list STATUS]
       pf_deqp [--mock] --deqp <dEQP arguments>   (the child)";

fn usage(why: &str) -> ExitCode {
    eprintln!("pf_deqp: {why}\n{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mock = args.first().map(String::as_str) == Some("--mock");
    if mock {
        args.remove(0);
    }
    if args.first().map(String::as_str) == Some("--deqp") {
        return child::run(mock, &args[1..]);
    }
    if args.first().map(String::as_str) == Some("--summary") {
        let Some(f) = args.get(1) else { return usage("--summary takes the results file") };
        let list = match args.get(2).map(String::as_str) {
            Some("--list") => match args.get(3) {
                Some(s) => Some(s.as_str()),
                None => return usage("--list takes a status"),
            },
            Some(a) => return usage(&format!("unknown argument {a}")),
            None => None,
        };
        return summary(Path::new(f), list);
    }

    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default();
    /* the module first: the defaults below are its own */
    let mut m = linked_module().unwrap_or(MODULES[0]);
    if args.first().map(String::as_str) == Some("--module") {
        match args.get(1).and_then(|n| module(n)) {
            Some(x) => m = x,
            None => return usage("--module takes gles2 or gles3"),
        }
        args.drain(..2);
    }
    /* the child is this program: its module and library decide */
    if cfg!(pf_deqp_linked) && std::env::var_os(CHILD_EXE_ENV).is_none() {
        if let Some(why) = module_refusal(m, linked_module(), yakogl::REPORT_ES2) {
            return usage(&why);
        }
    }
    let mut o = Opts {
        mock,
        results: PathBuf::new(),
        cases: exe_dir.join(format!("{}-mustpass.txt", m.name)),
        filters: Vec::new(),
        data: exe_dir.join("data"),
        timeout: Duration::from_secs(120),
        batch: 100,
        max_wedged: 3,
        surface: 256,
        rerun_lost: false,
        keep_qpa: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |what: &str| it.next().cloned().ok_or_else(|| format!("{a} takes {what}"));
        let num = |v: Result<String, String>| -> Result<u64, String> {
            let v = v?;
            v.parse::<u64>().ok().filter(|n| *n > 0).ok_or_else(|| format!("{a}: {v} is not a count above 0"))
        };
        let r = match a.as_str() {
            "--results" => val("a file").map(|v| o.results = v.into()),
            "--cases" => val("a file").map(|v| o.cases = v.into()),
            "--filter" => val("a pattern").map(|v| o.filters.push(v)),
            "--data" => val("a directory").map(|v| o.data = v.into()),
            "--timeout" => num(val("seconds")).map(|n| o.timeout = Duration::from_secs(n)),
            "--batch" => num(val("a count")).map(|n| o.batch = n as usize),
            "--max-wedged" => num(val("a count")).map(|n| o.max_wedged = n as usize),
            "--surface" => num(val("a size")).map(|n| o.surface = n as u32),
            "--rerun-lost" => {
                o.rerun_lost = true;
                Ok(())
            }
            "--keep-qpa" => {
                o.keep_qpa = true;
                Ok(())
            }
            _ => Err(format!("unknown argument {a}")),
        };
        if let Err(e) = r {
            return usage(&e);
        }
    }
    if o.results.as_os_str().is_empty() {
        return usage("--results is required");
    }
    if !o.data.join(m.name).is_dir() {
        return usage(&format!(
            "{} has no {}/ ({}'s data directory; --data names it)",
            o.data.display(),
            m.name,
            m.title
        ));
    }
    let cases = match read_cases(&o.cases, &o.filters) {
        Ok(c) if c.is_empty() => return usage(&format!("no case of {} matches the filters", o.cases.display())),
        Ok(c) => c,
        Err(e) => return usage(&format!("{}: {e}", o.cases.display())),
    };
    let exe = match std::env::var_os(CHILD_EXE_ENV).map(|e| Ok(e.into())).unwrap_or_else(std::env::current_exe) {
        Ok(e) => e,
        Err(e) => return usage(&format!("current_exe: {e}")),
    };
    println!("pf_deqp: build {}", yakogl_mali_panfrost::BUILD);

    /* what an earlier run left */
    let mut had = read_results(&o.results);
    let inflight = PathBuf::from(format!("{}.inflight", o.results.display()));
    let boot = boot_id();
    let res = match Results::open(&o.results) {
        Ok(r) => r,
        Err(e) => return usage(&format!("{}: {e}", o.results.display())),
    };
    let work = PathBuf::from(format!("{}.d", o.results.display()));
    if let Err(e) = std::fs::create_dir_all(&work) {
        return usage(&format!("{}: {e}", work.display()));
    }
    let seq = std::fs::read_dir(&work)
        .map(|d| {
            d.filter_map(|e| {
                let n = e.ok()?.file_name().into_string().ok()?;
                n.strip_prefix('p')?.split('.').next()?.parse::<usize>().ok()
            })
            .max()
            .map_or(0, |m| m + 1)
        })
        .unwrap_or(0);
    let rec = PathBuf::from(format!("{}.run", o.results.display()));
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let mut lines = vec![
        format!("build={}", yakogl_mali_panfrost::BUILD),
        format!("module={}", m.name),
        format!("boot_id={boot}"),
        format!("kernel={}", kernel.trim()),
    ];
    if o.mock {
        lines.push("mock=1".into());
    }
    if std::env::var_os(CHILD_EXE_ENV).is_some() {
        /* not this program's dEQP and library: Mesa's, or a test's */
        lines.push(format!("child={}", exe.file_name().unwrap_or_default().to_string_lossy()));
    }
    record(&rec, &lines);
    let mut run = Run {
        o: &o,
        exe,
        work,
        res,
        inflight: inflight.clone(),
        boot: boot.clone(),
        seq,
        wedged: 0,
        record: rec,
        gpu_recorded: false,
    };
    if let Ok(text) = std::fs::read_to_string(&inflight) {
        let mut f = text.trim_end().splitn(2, '\t');
        let (case, then) = (f.next().unwrap_or(""), f.next().unwrap_or(""));
        if !case.is_empty() && !had.contains_key(case) && cases.iter().any(|c| c == case) {
            if then != boot {
                let r = Row::lost(case, "board-lost: running when the board went down (another boot id now)");
                run.note(&r);
                had.insert(case.to_string(), r);
            } else {
                println!("pf_deqp: {case} was running when the runner stopped (same boot): it runs again");
            }
        }
    }
    let done = |r: &Row| !(o.rerun_lost && r.status == "Lost");
    let todo: Vec<String> = cases.iter().filter(|c| !had.get(*c).is_some_and(done)).cloned().collect();
    println!(
        "pf_deqp: {} case(s) selected, {} with a line already, {} to run; batches of {}, timeout {} s a case{}",
        cases.len(),
        cases.len() - todo.len(),
        todo.len(),
        o.batch,
        o.timeout.as_secs(),
        if o.mock { ", on the G31 mock OSAL" } else { "" }
    );
    let mut todo: std::collections::VecDeque<String> = todo.into();
    let mut stopped = false;
    let total = todo.len();
    let t0 = Instant::now();
    while !todo.is_empty() {
        let batch: Vec<String> = todo.iter().take(o.batch).cloned().collect();
        let (got, stop) = match run.child(&batch) {
            Ok(x) => x,
            Err(e) => {
                println!("pf_deqp: STOPPING: could not run a child: {e}");
                stopped = true;
                break;
            }
        };
        todo.retain(|c| !got.contains(c));
        println!("pf_deqp: {}/{} case(s) run, {:.0} s", total - todo.len(), total, t0.elapsed().as_secs_f64());
        if let Some(why) = stop {
            println!("pf_deqp: STOPPING: {why}; {} case(s) not run (run again to go on)", todo.len());
            stopped = true;
            break;
        }
    }
    let _ = std::io::stdout().flush();
    let _ = summary(&o.results, None);
    let _ = std::fs::remove_file(&inflight);
    if stopped {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_runs_on_the_library_and_the_deqp_it_needs() {
        let [es2, es3] = MODULES;
        assert_eq!((module("gles2"), module("gles3"), module("gles31")), (Some(es2), Some(es3), None));
        assert_eq!(module_refusal(es2, Some(es2), true), None);
        assert_eq!(module_refusal(es3, Some(es3), false), None);
        assert!(module_refusal(es2, Some(es2), false).unwrap().contains("reports ES 3.0: build with --features"));
        assert!(module_refusal(es3, Some(es3), true).unwrap().contains("reports ES 2.0: build without --features"));
        assert!(module_refusal(es3, Some(es2), true).unwrap().starts_with("dEQP-GLES2 is linked in, not dEQP-GLES3"));
    }

    #[test]
    fn a_pattern_matches_a_subtree_and_nothing_else() {
        assert!(glob("dEQP-GLES2.functional.color_clear.*", "dEQP-GLES2.functional.color_clear.single_rgb"));
        assert!(!glob("dEQP-GLES2.functional.color_clear.*", "dEQP-GLES2.functional.color_clearx"));
        assert!(glob("dEQP-GLES2.info.*", "dEQP-GLES2.info.vendor"));
        assert!(glob("*.fbo.*", "dEQP-GLES2.functional.fbo.api.valid_tex2d_attachments"));
        assert!(glob("dEQP-GLES2.info.vendor", "dEQP-GLES2.info.vendor"));
        assert!(!glob("dEQP-GLES2.info.vendor", "dEQP-GLES2.info.vendors"));
        assert!(glob("*", ""));
    }

    #[test]
    fn an_end_line_is_deqps_status_unless_the_case_lost_work() {
        let pass = "dEQP-GLES2.info.vendor\tPass\tPass\t0\t0\t0\t0\t-\t-";
        let r = row_of_end(pass, 0.5).unwrap();
        assert_eq!((r.status.as_str(), r.detail.as_str(), r.refusal.as_str()), ("Pass", "Pass", "-"));
        let refused = "c\tFail\tImage comparison failed\t2\t1\t0\t0\tcompile: texture2DLod is not lowered yet\t-";
        let r = row_of_end(refused, 1.0).unwrap();
        assert_eq!((r.status.as_str(), r.refused, r.shaders), ("Fail", 2, 1));
        assert_eq!(r.refusal, "compile: texture2DLod is not lowered yet");
        let faulted = "c\tPass\tPass\t0\t0\t0\t2\t-\tkick 4: job at 0x1000 exception status 0x58, fault pointer 0x0";
        let r = row_of_end(faulted, 1.0).unwrap();
        assert_eq!(r.status, "Fault");
        assert_eq!(
            r.detail,
            "work lost 0, faulted jobs 2; dEQP Pass: Pass; kick 4: job at 0x1000 exception status 0x58, fault pointer 0x0"
        );
        let lost = "c\tPass\tPass\t0\t0\t1\t0\t-\t-";
        assert_eq!(row_of_end(lost, 0.0).unwrap().status, "Fault");
        let stopped = "c\tCompatibilityWarning\tSuspicious performance behavior\t0\t0\t0\t3\t-\tkick 9: job at 0x2000 exception status 0x0\t3\t1\t1";
        let r = row_of_end(stopped, 30.0).unwrap();
        assert_eq!((r.status.as_str(), r.faults, r.recovered, r.alive), ("JobTimeout", 3, true, true));
        assert!(r.detail.starts_with("stopped jobs 3 (never ended"), "{}", r.detail);
        assert!(r.detail.contains("and finished later work; dEQP CompatibilityWarning"), "{}", r.detail);
        let both = "c\tPass\tPass\t0\t0\t0\t3\t-\t-\t1\t0\t0";
        let r = row_of_end(both, 1.0).unwrap();
        assert_eq!(r.status, "Fault");
        assert!(r.detail.starts_with("work lost 0, faulted jobs 2, stopped jobs 1;"), "{}", r.detail);
        assert!(row_of_end("c\tPass\tPass\t0\t0", 0.0).is_none());
    }

    #[test]
    fn a_row_reads_back_as_written() {
        let r = Row {
            case: "dEQP-GLES2.functional.fbo.x".into(),
            status: "Fail".into(),
            detail: "Image\tcomparison\nfailed".into(),
            refused: 1,
            shaders: 0,
            lost: 0,
            faults: 0,
            refusal: "draw: mali: x".into(),
            seconds: 1.25,
            ..Row::default()
        };
        let back = Row::parse(&r.line()).unwrap();
        assert_eq!(back.detail, "Image comparison failed");
        assert_eq!(Row { detail: "Image comparison failed".into(), ..r }, back);
        assert!(Row::parse(HEADER).is_none());
    }
}
