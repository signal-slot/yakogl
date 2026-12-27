// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `pf_deqp`'s runner (src/bin/pf_deqp.rs): the case list and its filters,
//! one line per case, the T6's Lost reasons, the per-case timeout, the stop
//! after wedged cases and resuming. The child is a stand-in (`PF_DEQP_CHILD`,
//! a shell script that prints the child's lines), so these run on any host
//! and in the gate. `a_few_cases_run_end_to_end_on_the_mock` runs the real
//! dEQP on the G31 mock OSAL; it needs a `pf_deqp` built with a dEQP module
//! (`PF_DEQP_LIB`, README.md) on the library that module runs on
//! (`--features report-es2` for gles2, without it for gles3), and is ignored
//! otherwise.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The stand-in: for each case of `--deqp-caselist-file`, its start line
/// and, by its name, an end line (Pass; `fault`: a faulted job; `refuse`: a
/// refused compile), a Fail after which dEQP gives up on its list (`abort`),
/// nothing (`unknown`: dEQP does not know it), a crash
/// (`crash`: SIGKILL inside the case, a signal with no core dump, so how fast the host ends a crash cannot race `--timeout`) or a hang (`hang`); `timeout`: jobs
/// the kernel stopped at its job timeout, the GPU working after them;
/// `stuck`: one stopped job and no kick finished after it, nor in the case;
/// `late`: the child exits at once and the lines of this case and of those
/// after it come 2.5 s apart, as a reader slower than the child sees them.
const STAND_IN: &str = r#"#!/bin/sh
list=
for a in "$@"; do case $a in --deqp-caselist-file=*) list=${a#*=} ;; esac; done
[ -n "$list" ] || { echo "stand-in: no case list" >&2; exit 3; }
echo "pf_deqp: build stand-in"
echo "yakogl-mali-panfrost: /dev/dri/renderD128 panfrost 1.4.0, gpu_id 0x70930000, tiler_features 0x209"
while read -r c; do
  case $c in *unknown*) continue ;; esac
  echo "pf_deqp: case-start $c"
  echo "Test case '$c'.."
  case $c in
    *abort*) printf 'pf_deqp: case-end\t%s\tFail\tFail\t0\t0\t0\t0\t-\t-\n' "$c"; echo "Test run was ABORTED!"; exit 1 ;;
    *crash*) kill -KILL $$ ;;
    *hang*) sleep 60 ;;
    *late*)
      # fd 3: dash gives a background list /dev/null for stdin, `<&0` too
      exec 3<&0
      {
        sleep 2.5
        printf 'pf_deqp: case-end\t%s\tPass\tPass\t0\t0\t0\t0\t-\t-\n' "$c"
        while read -r c; do
          echo "pf_deqp: case-start $c"
          sleep 2.5
          printf 'pf_deqp: case-end\t%s\tPass\tPass\t0\t0\t0\t0\t-\t-\n' "$c"
        done
      } <&3 &
      exit 0 ;;
    *fault*) printf 'pf_deqp: case-end\t%s\tPass\tPass\t0\t0\t0\t1\t-\tkick 1: job at 0x1000 exception status 0x58, fault pointer 0x0\n' "$c" ;;
    *timeout*) printf 'pf_deqp: case-end\t%s\tCompatibilityWarning\tSuspicious performance behavior\t0\t0\t0\t2\t-\tkick 3: job at 0x2000 exception status 0x0\t2\t1\t1\n' "$c" ;;
    *stuck*) printf 'pf_deqp: case-end\t%s\tPass\tPass\t0\t0\t0\t1\t-\tkick 3: job at 0x2000 exception status 0x0\t1\t0\t0\n' "$c" ;;
    *refuse*) printf 'pf_deqp: case-end\t%s\tFail\tFail\t0\t1\t0\t0\tcompile: texture2DLod is not lowered yet\t-\n' "$c" ;;
    *) printf 'pf_deqp: case-end\t%s\tPass\tPass\t0\t0\t0\t0\t-\t-\n' "$c" ;;
  esac
done < "$list"
"#;

/// A test's directory, and the arguments before the others (`--module`).
struct Dir(PathBuf, &'static [&'static str]);

impl Dir {
    fn new(name: &str) -> Dir {
        Dir::of(name, "gles2", &["--module", "gles2"])
    }

    /// With the data directory of `module`.
    fn of(name: &str, module: &str, args: &'static [&'static str]) -> Dir {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pf_deqp-{name}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("data").join(module)).unwrap();
        let s = d.join("stand-in.sh");
        std::fs::write(&s, STAND_IN).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&s, std::fs::Permissions::from_mode(0o755)).unwrap();
        Dir(d, args)
    }

    fn cases(&self, names: &[&str]) -> PathBuf {
        let p = self.0.join("cases.txt");
        std::fs::write(&p, names.iter().map(|n| format!("{n}\n")).collect::<String>()).unwrap();
        p
    }

    fn run(&self, cases: &Path, extra: &[&str]) -> (i32, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_pf_deqp"))
            .env("PF_DEQP_CHILD", self.0.join("stand-in.sh"))
            .args(self.1)
            .arg("--results")
            .arg(self.0.join("results.tsv"))
            .arg("--cases")
            .arg(cases)
            .arg("--data")
            .arg(self.0.join("data"))
            .args(extra)
            .output()
            .unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// (case, status, detail) of each line of the results file.
    fn results(&self) -> Vec<(String, String, String)> {
        std::fs::read_to_string(self.0.join("results.tsv"))
            .unwrap_or_default()
            .lines()
            .skip(1)
            .map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                assert_eq!(f.len(), 9, "{l}");
                (f[0].to_string(), f[1].to_string(), f[2].to_string())
            })
            .collect()
    }
}

fn status_of<'a>(rows: &'a [(String, String, String)], case: &str) -> (&'a str, &'a str) {
    let r = rows.iter().find(|r| r.0 == case).unwrap_or_else(|| panic!("no line for {case}: {rows:?}"));
    (r.1.as_str(), r.2.as_str())
}

/// A subtree runs in batches: a crash and a hang lose their own case only
/// (the rest goes on in a fresh child), a faulted job is a Fault, a name the
/// child never begins is not-run; a case outside the filter gets no line.
/// A second run with nothing left runs no child.
#[test]
fn each_case_gets_one_line_and_a_crash_or_a_hang_loses_only_its_own() {
    let d = Dir::new("lines");
    let cases = d.cases(&[
        "dEQP-GLES2.a.pass1",
        "dEQP-GLES2.a.crash",
        "dEQP-GLES2.a.pass2",
        "dEQP-GLES2.a.hang",
        "dEQP-GLES2.a.fault",
        "dEQP-GLES2.a.refuse",
        "dEQP-GLES2.b.pass4",
        "dEQP-GLES2.a.unknown",
        "dEQP-GLES2.a.pass3",
    ]);
    let (rc, out) =
        d.run(&cases, &["--filter", "dEQP-GLES2.a.*", "--timeout", "2", "--batch", "3", "--max-wedged", "5"]);
    assert_eq!(rc, 0, "{out}");
    let rows = d.results();
    assert_eq!(rows.len(), 8, "{rows:?}");
    assert_eq!(status_of(&rows, "dEQP-GLES2.a.pass1").0, "Pass");
    let (s, why) = status_of(&rows, "dEQP-GLES2.a.crash");
    assert!(s == "Lost" && why.starts_with("chunk-crash"), "{s} {why}");
    assert_eq!(status_of(&rows, "dEQP-GLES2.a.pass2").0, "Pass");
    let (s, why) = status_of(&rows, "dEQP-GLES2.a.hang");
    assert!(s == "Lost" && why.starts_with("chunk-hang"), "{s} {why}");
    let (s, why) = status_of(&rows, "dEQP-GLES2.a.fault");
    assert_eq!(s, "Fault");
    assert!(why.starts_with("work lost 0, faulted jobs 1; dEQP Pass"), "{why}");
    assert_eq!(status_of(&rows, "dEQP-GLES2.a.refuse").0, "Fail");
    let (s, why) = status_of(&rows, "dEQP-GLES2.a.unknown");
    assert!(s == "Lost" && why.starts_with("not-run"), "{s} {why}");
    assert_eq!(status_of(&rows, "dEQP-GLES2.a.pass3").0, "Pass");
    assert!(!rows.iter().any(|r| r.0.contains(".b.")), "{rows:?}");
    let refusal = std::fs::read_to_string(d.0.join("results.tsv")).unwrap();
    assert!(refusal.contains("\tcompile: texture2DLod is not lowered yet\t"), "{refusal}");

    /* the run record: the build, and the GPU line once, without the node's path */
    let record = std::fs::read_to_string(d.0.join("results.tsv.run")).unwrap();
    assert!(record.starts_with("build="), "{record}");
    assert_eq!(record.matches("gpu=panfrost 1.4.0, gpu_id 0x70930000, tiler_features 0x209\n").count(), 1, "{record}");
    assert!(record.contains("\nboot_id=") && record.contains("\nkernel="), "{record}");

    let (rc, out) = d.run(&cases, &["--filter", "dEQP-GLES2.a.*", "--timeout", "2"]);
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("8 with a line already, 0 to run"), "{out}");
    assert!(!out.contains("child p"), "{out}");
    assert_eq!(d.results().len(), 8);
}

/// The lines a child left in the pipe are read to their end after it is
/// gone, past `PIPE_GRACE` in all: no case it ended is Lost.
#[test]
fn a_child_gone_before_its_lines_are_read_loses_no_case() {
    let d = Dir::new("late");
    let cases = d.cases(&["dEQP-GLES2.l.late1", "dEQP-GLES2.l.late2", "dEQP-GLES2.l.late3"]);
    let (rc, out) = d.run(&cases, &[]);
    assert_eq!(rc, 0, "{out}");
    let rows = d.results();
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["Pass"; 3], "{rows:?}");
    assert_eq!(out.matches("pf_deqp: child p").count(), 1, "one child ran them: {out}");
}

/// Resuming: cases with a line are not run again, the case that was running
/// when the board went down (another boot id in the in-flight file) is Lost
/// board-lost, the rest runs.
#[test]
fn a_resumed_run_goes_on_after_the_last_line_and_names_the_case_the_board_lost() {
    let d = Dir::new("resume");
    let cases = d.cases(&["dEQP-GLES2.r.pass1", "dEQP-GLES2.r.pass2", "dEQP-GLES2.r.pass3", "dEQP-GLES2.r.pass4"]);
    let (rc, out) = d.run(&cases, &["--filter", "dEQP-GLES2.r.pass1"]);
    assert_eq!(rc, 0, "{out}");
    let inflight = format!("{}.inflight", d.0.join("results.tsv").display());
    std::fs::write(&inflight, "dEQP-GLES2.r.pass2\tanother-boot\n").unwrap();
    let (rc, out) = d.run(&cases, &[]);
    assert_eq!(rc, 0, "{out}");
    /* the board-lost line is written first, so it counts */
    assert!(out.contains("2 with a line already, 2 to run"), "{out}");
    let rows = d.results();
    let names: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(names, ["dEQP-GLES2.r.pass1", "dEQP-GLES2.r.pass2", "dEQP-GLES2.r.pass3", "dEQP-GLES2.r.pass4"]);
    let (s, why) = status_of(&rows, "dEQP-GLES2.r.pass2");
    assert!(s == "Lost" && why.starts_with("board-lost"), "{s} {why}");
    /* --rerun-lost runs it again; its new line is its result */
    let (rc, out) = d.run(&cases, &["--rerun-lost"]);
    assert_eq!(rc, 0, "{out}");
    let rows = d.results();
    assert_eq!(rows.last().map(|r| (r.0.as_str(), r.1.as_str())), Some(("dEQP-GLES2.r.pass2", "Pass")));
    let sum =
        Command::new(env!("CARGO_BIN_EXE_pf_deqp")).arg("--summary").arg(d.0.join("results.tsv")).output().unwrap();
    let sum = String::from_utf8_lossy(&sum.stdout);
    assert!(sum.contains(": 4 case(s)") && sum.contains("      4  Pass"), "{sum}");
}

/// Wedged: after --max-wedged bad cases in a row the run stops, exit 1, and
/// the cases after them get no line (a later run goes on with them).
#[test]
fn consecutive_crashes_stop_the_run() {
    let d = Dir::new("wedge");
    let cases = d.cases(&["dEQP-GLES2.w.crash1", "dEQP-GLES2.w.crash2", "dEQP-GLES2.w.pass"]);
    let (rc, out) = d.run(&cases, &["--max-wedged", "2"]);
    assert_eq!(rc, 1, "{out}");
    assert!(out.contains("STOPPING: 2 consecutive cases after which the GPU finished no work"), "{out}");
    let rows = d.results();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(!rows.iter().any(|r| r.0 == "dEQP-GLES2.w.pass"));
}

/// Cases whose jobs the kernel stopped at its job timeout are `JobTimeout`,
/// and they do not stop the run while the GPU finishes work after them
/// (dEQP-GLES2 flush_finish.*); with no kick finished after them, and none
/// in the case, they count as wedged as a crash does.
#[test]
fn job_timeouts_stop_the_run_only_when_the_gpu_finishes_nothing() {
    let d = Dir::new("jobtimeout");
    let cases =
        d.cases(&["dEQP-GLES2.t.timeout1", "dEQP-GLES2.t.timeout2", "dEQP-GLES2.t.timeout3", "dEQP-GLES2.t.pass"]);
    let (rc, out) = d.run(&cases, &["--max-wedged", "2"]);
    assert_eq!(rc, 0, "{out}");
    let rows = d.results();
    assert_eq!(rows.iter().filter(|r| r.1 == "JobTimeout").count(), 3, "{rows:?}");
    let d = Dir::new("stuck");
    let cases = d.cases(&["dEQP-GLES2.t.stuck1", "dEQP-GLES2.t.stuck2", "dEQP-GLES2.t.pass"]);
    let (rc, out) = d.run(&cases, &["--max-wedged", "2"]);
    assert_eq!(rc, 1, "{out}");
    assert!(out.contains("STOPPING: 2 consecutive cases after which the GPU finished no work"), "{out}");
    let rows = d.results();
    assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["JobTimeout", "JobTimeout"], "{rows:?}");
}

/// dEQP aborts its list after a case whose clean-up failed: the cases after
/// it go to the next child and are not lost, an unknown one still is.
#[test]
fn an_aborted_list_goes_on_in_the_next_child() {
    let d = Dir::new("abort");
    let names = [
        "dEQP-GLES2.x.pass1",
        "dEQP-GLES2.x.abort1",
        "dEQP-GLES2.x.abort2",
        "dEQP-GLES2.x.unknown",
        "dEQP-GLES2.x.pass2",
    ];
    let (rc, out) = d.run(&d.cases(&names), &[]);
    assert_eq!(rc, 0, "{out}");
    let rows = d.results();
    let got = names.map(|n| status_of(&rows, n).0.to_string());
    assert_eq!(got, ["Pass", "Fail", "Fail", "Lost", "Pass"], "{rows:?}");
}

#[test]
fn usage_errors_exit_2() {
    let d = Dir::new("usage");
    let cases = d.cases(&["dEQP-GLES2.u.pass"]);
    assert_eq!(d.run(&cases, &["--filter", "nothing.*"]).0, 2);
    assert_eq!(d.run(&cases, &["--batch", "0"]).0, 2);
    assert_eq!(d.run(&cases, &["--bogus"]).0, 2);
}

/// `--module gles3` reads `gles3/` of the data directory and says so in the
/// run's record; the module defaults to the one linked in, gles2
/// without dEQP.
#[test]
fn the_module_names_the_data_directory() {
    let d = Dir::of("module-gles3", "gles3", &["--module", "gles3"]);
    let cases = d.cases(&["dEQP-GLES3.m.pass"]);
    let (rc, out) = d.run(&cases, &[]);
    assert_eq!(rc, 0, "{out}");
    assert_eq!(status_of(&d.results(), "dEQP-GLES3.m.pass").0, "Pass");
    let rec = std::fs::read_to_string(d.0.join("results.tsv.run")).unwrap();
    assert!(rec.lines().any(|l| l == "module=gles3"), "{rec}");
    let by_default = Dir::of("module-default", "gles3", &[]).run(&cases, &[]).0;
    assert_eq!(by_default, if cfg!(pf_deqp_gles3) { 0 } else { 2 }, "gles2's data directory is not there");
    assert_eq!(Dir::of("module-bogus", "gles3", &["--module", "gles31"]).run(&cases, &[]).0, 2);
}

/// mesa-deqp-child.sh: a stock dEQP's console output (a program that prints
/// dEQP's lines) becomes the same results file, by case name, with the crash
/// of a case Lost and the record naming the child.
#[test]
fn a_stock_deqp_gives_the_same_results_file() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new("mesa");
    let deqp = d.0.join("deqp-gles3");
    std::fs::write(
        &deqp,
        r#"#!/bin/sh
for a in "$@"; do case $a in --deqp-caselist-file=*) list=${a#*=} ;; esac; done
echo "dEQP Core git-0 (0x0) starting.."
while read -r c; do
  printf "\nTest case '%s'..\n" "$c"
  case $c in
    *crash*) kill -SEGV $$ ;;
    *notsup*) echo "  NotSupported (GL_EXT_x (a) not supported at y.cpp:1)" ;;
    *) echo "  Pass (Pass)" ;;
  esac
done < "$list"
echo "DONE!"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&deqp, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cases = d.cases(&["dEQP-GLES3.s.pass", "dEQP-GLES3.s.notsup", "dEQP-GLES3.s.crash", "dEQP-GLES3.s.last"]);
    let out = Command::new(env!("CARGO_BIN_EXE_pf_deqp"))
        .env("PF_DEQP_CHILD", Path::new(env!("CARGO_MANIFEST_DIR")).join("mesa-deqp-child.sh"))
        .env("MESA_DEQP", &deqp)
        .args(["--module", "gles2", "--results"])
        .arg(d.0.join("results.tsv"))
        .arg("--cases")
        .arg(&cases)
        .arg("--data")
        .arg(d.0.join("data"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let rows = d.results();
    assert_eq!(status_of(&rows, "dEQP-GLES3.s.pass"), ("Pass", "Pass"));
    assert_eq!(status_of(&rows, "dEQP-GLES3.s.notsup"), ("NotSupported", "GL_EXT_x (a) not supported at y.cpp:1"));
    let (s, why) = status_of(&rows, "dEQP-GLES3.s.crash");
    assert!(s == "Lost" && why.starts_with("chunk-crash"), "{s} {why}");
    assert_eq!(status_of(&rows, "dEQP-GLES3.s.last").0, "Pass");
    let rec = std::fs::read_to_string(d.0.join("results.tsv.run")).unwrap();
    assert!(rec.lines().any(|l| l == "child=mesa-deqp-child.sh"), "{rec}");
}

/// The real dEQP, linked in, on the G31 mock OSAL: cases of several groups
/// (info, color_clear, a shaders group, a texture group, fbo) each get a
/// line from dEQP itself (none Lost), the info cases pass, and a second run
/// has nothing left.
#[test]
#[cfg_attr(
    not(pf_deqp_linked),
    ignore = "pf_deqp built without dEQP: PF_DEQP_LIB (tools/mali/panfrost/deqp-build.sh --host)"
)]
#[cfg_attr(
    all(
        pf_deqp_linked,
        any(all(pf_deqp_gles3, feature = "report-es2"), all(not(pf_deqp_gles3), not(feature = "report-es2")))
    ),
    ignore = "pf_deqp's library reports the other ES version than its dEQP module needs (README.md, pf_deqp)"
)]
fn a_few_cases_run_end_to_end_on_the_mock() {
    let Some(data) = option_env!("PF_DEQP_DATA") else {
        panic!("PF_DEQP_DATA is set by build.rs with PF_DEQP_LIB");
    };
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pf_deqp-mock");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let gles3 = cfg!(pf_deqp_gles3);
    let module = if gles3 { "gles3" } else { "gles2" };
    let mustpass = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../cts/{module}-mustpass.txt"));
    let filters = if gles3 {
        [
            "dEQP-GLES3.info.*",
            "dEQP-GLES3.functional.color_clear.single_rgb",
            "dEQP-GLES3.functional.color_clear.masked_rgba",
            "dEQP-GLES3.functional.shaders.arrays.length.float_vertex",
            "dEQP-GLES3.functional.texture.format.unsized.rgba_unsigned_byte_2d_pot",
            "dEQP-GLES3.functional.fbo.completeness.renderable.renderbuffer.color0.rgb565",
        ]
    } else {
        [
            "dEQP-GLES2.info.*",
            "dEQP-GLES2.functional.color_clear.single_rgb",
            "dEQP-GLES2.functional.color_clear.masked_rgba",
            "dEQP-GLES2.functional.shaders.operator.binary_operator.add.lowp_vec2_vertex",
            "dEQP-GLES2.functional.texture.format.rgba8888_2d_pot",
            "dEQP-GLES2.functional.fbo.completeness.renderable.renderbuffer.color0.rgb565",
        ]
    };
    let run = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_pf_deqp"));
        c.arg("--mock").arg("--results").arg(d.join("results.tsv")).arg("--cases").arg(&mustpass);
        c.arg("--data").arg(data).args(["--batch", "4", "--timeout", "120"]);
        for f in filters {
            c.args(["--filter", f]);
        }
        let out = c.output().unwrap();
        (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let (rc, out) = run();
    assert_eq!(rc, 0, "{out}");
    let text = std::fs::read_to_string(d.join("results.tsv")).unwrap();
    let rows: Vec<Vec<&str>> = text.lines().skip(1).map(|l| l.split('\t').collect()).collect();
    assert!(rows.len() >= 11, "{text}");
    for r in &rows {
        assert_ne!(r[1], "Lost", "{text}");
        assert_ne!(r[1], "Fault", "{text}");
    }
    for r in rows.iter().filter(|r| r[0].contains(".info.")) {
        assert_eq!(r[1], "Pass", "{text}");
    }
    for f in &filters[1..] {
        assert!(rows.iter().any(|r| r[0] == *f), "no line for {f}: {text}");
    }
    let (rc, out) = run();
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("0 to run"), "{out}");
}
