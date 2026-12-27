// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Stamps the binaries with `git describe --always --dirty` (anything that
//! produces a row prints its own build first), as tools/mali/panthor/build.rs
//! does, and compiles gl_test.c for `pf_gltest` and the Orange Pi's GL programs.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// gl_test.c, the GL suite every board runs, as tools/mali/panthor/build.rs
/// compiles it for `panthor-gltest` (the same flags: the hosted printf arm,
/// the Mali arm, the GLSL ES 1.00 shader set, every warning an error):
/// `pf_gltest` links it; its GL and OSAL symbols are the `yakogl` crate's.
///
/// The compiler is run here rather than through the `cc` crate: a new
/// dependency changes Cargo.lock, and a Cargo.lock change selects every
/// row of tools/check.sh for what is a Mali tool.
///
/// The compiler: for the host, `$CC` or `cc`. For another target, the one
/// named by `CC_<target>`, `TARGET_CC` or `CARGO_TARGET_<TARGET>_LINKER`
/// (the README's build sets the last: aarch64-linux-gnu-gcc), a linker
/// only when it is a C compiler driver (`rust-lld`, the musl build of the
/// other binaries, is not). With none the file is not compiled: the crate is
/// then only checked or linted for that target (the gate's aarch64 clippy
/// row; the runners carry no cross gcc), or its other binaries are built
/// (`pf_gltest` alone needs gl_test.o). The host build compiles the same source with the same
/// flags, so the gate compiles the Mali arm on every run of the crate.
fn gl_test() {
    let env = |k: &str| {
        println!("cargo:rerun-if-env-changed={k}");
        std::env::var(k).ok().filter(|v| !v.is_empty())
    };
    let target = std::env::var("TARGET").unwrap_or_default();
    let host = std::env::var("HOST").unwrap_or_default();
    let compiler = if target == host {
        Some(env("CC").unwrap_or_else(|| "cc".into()))
    } else {
        env(&format!("CC_{}", target.replace('-', "_"))).or_else(|| env("TARGET_CC")).or_else(|| {
            env(&format!("CARGO_TARGET_{}_LINKER", target.to_uppercase().replace('-', "_")))
                .filter(|l| l.ends_with("cc") || l.ends_with("clang"))
        })
    };
    let Some(compiler) = compiler else {
        return;
    };
    opi_gl(&compiler, target == host);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let pvrlab = root.join("driver/tools/pvrlab");
    let src = pvrlab.join("gl_test.c");
    for dep in [
        src.clone(),
        pvrlab.join("gl_test_shaders_es100.h"),
        root.join("include"),
        root.join("src/gl_internal.h"),
        root.join("src/backend.h"),
        root.join("src/osal/osal_internal.h"),
    ] {
        println!("cargo:rerun-if-changed={}", dep.display());
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let obj = out.join("gl_test.o");
    let opt = if std::env::var("PROFILE").as_deref() == Ok("release") { "-O2" } else { "-O0" };
    let mut cc = Command::new(&compiler);
    cc.args([
        "-std=gnu11",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-g",
        opt,
        "-fPIC",
        "-ffunction-sections",
        "-fdata-sections",
    ])
    .args(["-DGL_TEST_USER=1", "-DYAKOGL_GPU_MALI=1", "-DGL_TEST_ES100=1"]);
    for inc in [root.join("include"), root.join("src"), root.join("src/osal"), pvrlab.clone(), root.join("driver/src")]
    {
        cc.arg("-I").arg(inc);
    }
    cc.arg("-c").arg(&src).arg("-o").arg(&obj);
    run(cc, "compile gl_test.c");
    let ar = if target == host {
        env("AR").unwrap_or_else(|| "ar".into())
    } else {
        /* the cross gcc's own ar, beside it: aarch64-linux-gnu-gcc -> -ar */
        compiler.strip_suffix("gcc").map_or_else(|| "ar".into(), |p| format!("{p}ar"))
    };
    let lib = out.join("libyakogl_gl_test.a");
    let _ = std::fs::remove_file(&lib);
    let mut a = Command::new(&ar);
    a.arg("crs").arg(&lib).arg(&obj);
    run(a, "archive gl_test.o");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=yakogl_gl_test");
    /* pf_gltest reads a refused compile's or link's whole message after
     * gl_test's own call (its __wrap_ functions); the calls inside the
     * library are not gl_test.o's and stay direct */
    for f in ["glCompileShader", "glLinkProgram"] {
        println!("cargo:rustc-link-arg-bin=pf_gltest=-Wl,--wrap={f}");
    }
}

/// The Orange Pi Zero 2W images' GL programs (tools/probes/orangepi_zero2w/
/// opi_gl_tri/src/gl_scene.c for `pf_opi_gl` and tests/opi_gl.rs,
/// opi_gl_spin/src/spin_scene.c for tests/opi_gl_spin.rs and, with
/// opi_gl_fault/src/fault_scene.c, tests/opi_gl_fault.rs), compiled
/// as gl_test.c is; their GL and EGL symbols are the `yakogl` crate's.
fn opi_gl(compiler: &str, native: bool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let probes = root.join("tools/probes/orangepi_zero2w");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR"));
    let mut objs = Vec::new();
    let sources = ["opi_gl_tri/src/gl_scene.c", "opi_gl_spin/src/spin_scene.c", "opi_gl_fault/src/fault_scene.c"];
    for src in sources.map(|s| probes.join(s)) {
        println!("cargo:rerun-if-changed={}", src.display());
        println!("cargo:rerun-if-changed={}", src.with_extension("h").display());
        let obj = out.join(src.with_extension("o").file_name().expect("a file"));
        let mut cc = Command::new(compiler);
        cc.args(["-std=gnu11", "-Wall", "-Wextra", "-Werror", "-g", "-O2", "-fPIC", "-I"]).arg(root.join("include"));
        cc.arg("-I").arg(probes.join("opi_gl_spin/src"));
        cc.arg("-c").arg(&src).arg("-o").arg(&obj);
        run(cc, &format!("compile {}", src.display()));
        objs.push(obj);
    }
    let ar = if native {
        "ar".into()
    } else {
        compiler.strip_suffix("gcc").map_or_else(|| "ar".into(), |p| format!("{p}ar"))
    };
    let lib = out.join("libyakogl_opi_gl.a");
    let _ = std::fs::remove_file(&lib);
    let mut a = Command::new(ar);
    a.arg("crs").arg(&lib).args(&objs);
    run(a, "archive the Orange Pi's GL programs");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=yakogl_opi_gl");
}

/// dEQP-GLES2 for `pf_deqp`: `PF_DEQP_LIB` names the directory
/// deqp-build.sh writes (`libpf_deqp_main.a`, `libpf_deqp.a`, `libs`,
/// `target`). The two archives and the C++ library are `pf_deqp`'s own
/// `#[link]`s (in the binary, so they come before the Rust libraries that
/// define the GL and EGL entry points they call, and before the C
/// library); their search path, dEQP's `-l` flags and the `--wrap`s of the
/// three test log calls
/// (`pf_deqp`'s per-case lines) are this build's. Without it `pf_deqp` is
/// built without dEQP (the cfg `pf_deqp_linked` unset): the runner and its
/// tests only.
fn deqp() {
    println!("cargo::rustc-check-cfg=cfg(pf_deqp_linked)");
    println!("cargo:rerun-if-env-changed=PF_DEQP_LIB");
    let Some(dir) = std::env::var_os("PF_DEQP_LIB").filter(|v| !v.is_empty()) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let read = |f: &str| {
        let p = dir.join(f);
        println!("cargo:rerun-if-changed={}", p.display());
        std::fs::read_to_string(&p).unwrap_or_else(|e| {
            panic!("PF_DEQP_LIB: {}: {e} (tools/mali/panfrost/deqp-build.sh writes it)", p.display())
        })
    };
    let target = std::env::var("TARGET").unwrap_or_default();
    let built_for = read("target");
    if built_for.trim() != target {
        panic!(
            "PF_DEQP_LIB={}: its objects are for {}, this build is for {target} (deqp-build.sh --host builds the host's)",
            dir.display(),
            built_for.trim()
        );
    }
    for a in ["libpf_deqp_main.a", "libpf_deqp.a"] {
        println!("cargo:rerun-if-changed={}", dir.join(a).display());
    }
    println!("cargo:rustc-link-search=native={}", dir.display());
    for f in ["qpTestLog_startCase", "qpTestLog_endCase", "qpTestLog_terminateCase"] {
        println!("cargo:rustc-link-arg-bin=pf_deqp=-Wl,--wrap={f}");
    }
    /* dEQP's own -l flags (the C library's, std links them too) and the
     * shared libraries a host build names by path. They come last on the
     * line, where the linker is back in -Bdynamic; a static program (the
     * board's, crt-static) takes them static as well. */
    let crt_static = std::env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|f| f.split(',').any(|f| f == "crt-static"));
    if crt_static {
        println!("cargo:rustc-link-arg-bin=pf_deqp=-Wl,-Bstatic");
    }
    for l in read("libs").lines().map(str::trim).filter(|l| !l.is_empty()) {
        println!("cargo:rustc-link-arg-bin=pf_deqp={l}");
    }
    println!("cargo:rustc-cfg=pf_deqp_linked");
    /* deqp-build.sh's data directory beside it (tests/deqp_runner.rs) */
    println!("cargo:rustc-env=PF_DEQP_DATA={}", dir.join("../data").display());
}

/// Run a build step; its failure stops the build with its output.
fn run(mut c: Command, what: &str) {
    match c.output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => panic!(
            "{what}: {c:?} failed ({}):\n{}{}",
            o.status,
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => panic!("{what}: {c:?} could not run: {e}"),
    }
}

/// The Slint sample's archive for `pf_slint`: `PF_SLINT_LIB` names the
/// directory slint-build.sh writes it in. Without it `pf_slint` is built
/// without the sample (the cfg `pf_slint_linked` unset).
fn slint() {
    println!("cargo::rustc-check-cfg=cfg(pf_slint_linked)");
    println!("cargo:rerun-if-env-changed=PF_SLINT_LIB");
    let Some(dir) = std::env::var_os("PF_SLINT_LIB").filter(|v| !v.is_empty()) else {
        return;
    };
    let lib = std::path::PathBuf::from(dir).join("libpf_slint_sample.a");
    assert!(lib.is_file(), "PF_SLINT_LIB: no {} (tools/mali/panfrost/slint-build.sh writes it)", lib.display());
    println!("cargo:rerun-if-changed={}", lib.display());
    println!("cargo:rustc-link-search=native={}", lib.parent().expect("a directory").display());
    println!("cargo:rustc-cfg=pf_slint_linked");
}

fn main() {
    gl_test();
    deqp();
    slint();
    let build = git(&["describe", "--always", "--dirty"]).unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=YAKOGL_MALI_PANFROST_BUILD={build}");
    // Run again when HEAD or the branch it names moves (not the index: see
    // tools/mali/panthor/build.rs). A path that does not exist is never
    // watched: cargo would rerun the script on every build.
    //
    // HEAD's reflog (`logs/HEAD`, this worktree's own) is the one file every
    // move of HEAD writes: a commit, amend, reset, merge or checkout appends
    // a line to it (core.logAllRefUpdates, on in a repository with a work
    // tree). HEAD itself changes on a checkout only, and the branch's loose
    // ref may not exist when the script runs: once `git gc` or `git
    // pack-refs` has moved the branch into packed-refs, the next commit
    // writes a new loose ref that was not watched and leaves HEAD and
    // packed-refs as they were, so the stamp stayed at the old commit. The
    // three are still watched for a repository that keeps no reflog, and
    // `reftable` for one whose refs (and logs) live there.
    let mut watch = ["logs/HEAD", "HEAD", "packed-refs", "reftable"].map(String::from).to_vec();
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch.push(r);
    }
    for p in watch {
        if let Some(path) = git(&["rev-parse", "--git-path", &p]) {
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    // `--dirty` follows the sources the binaries are built from: this
    // crate's, the library's and the files they take from beside it
    // (src/lib.rs's `#[path]`, src/gl_tri.rs's shaders), so an edit there
    // restamps them too.
    println!("cargo:rerun-if-changed=../panthor-gles/src/instrument.rs");
    println!("cargo:rerun-if-changed=../testdata/tri.vert");
    println!("cargo:rerun-if-changed=../testdata/tri.frag");
    println!("cargo:rerun-if-changed=src");
    // The binaries link the library: a library edit must restamp them too.
    println!("cargo:rerun-if-changed=../../../src");
}
