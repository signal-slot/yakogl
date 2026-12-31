// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Every cargo feature a C build path passes is forwarded by capi/Cargo.toml.
//!
//! Every C build of YakoGL ends in `cargo build -p yakogl-capi
//! --no-default-features --features <list>`. A name in that list that is not
//! a key of capi/Cargo.toml's `[features]` stops the build ("the package
//! 'yakogl-capi' does not contain this feature"), and the build that passes
//! it is usually a board image nobody builds on a pull request: the opt-in
//! ES 3.0 features `msaa-fbo`, `color-buffer-float` and `pvr-instance-divisor`
//! each had a CMake option before capi forwarded them.
//!
//! This test reads the files (include_str!, so the binary holds them) and
//! builds nothing. The names come from:
//! - capi/yakogl_capi.cmake: every `list(APPEND _features "<name>")` of
//!   yakogl_add_capi_archive(), `osal-${A_OSAL}` and `gpu-${A_GPU}` expanded
//!   with the values the callers and the function's own check allow;
//! - CMakeLists.txt and zephyr/CMakeLists.txt: every "the crate's `<name>`
//!   feature" their comments and option texts name, and the Zephyr file's
//!   `set(YAKOGL_<X> ON)` switches (the Kconfig mapping), each of which
//!   yakogl_capi.cmake must consume: an `if()` on it that turns it into a
//!   feature, or one in yakogl_add_rust_archive() that puts a variable in the
//!   environment cargo is run with (a build setting src/ reads with
//!   `option_env!`);
//! - baremetal.mk: every `CARGO_FEATURES :=` line;
//! - tools/hostharness/glmark2/mali/CMakeLists.txt: its literal `FEATURES`.
//!
//! Not covered: `YAKOGL_EXTRA_FEATURES` (tools/cts/host-deqp-run.sh's
//! EXTRA_FEATURES), whose names are the caller's and exist only at configure
//! time.
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-mali,shaderc-online,no-shader-table --test capi_feature_forward`
//!
//! The test reads no feature, so one GPU's builds run it: the Mali's, as the
//! Mali's glmark2 build is one of the files it reads, and the Mali's rows are
//! the ones a change of that file reaches (tools/hostharness/glmark2/
//! check.rows).
#![cfg(feature = "gpu-mali")]

use std::collections::{BTreeMap, BTreeSet};

// The files, held in the test binary (include_str!): a change to one of them
// rebuilds the binary, so the gate's test cache (tools/check.sh, the tree
// key) never reuses a pass from before the change.
const CAPI_MANIFEST: &str = include_str!("../capi/Cargo.toml");
const ROOT_MANIFEST: &str = include_str!("../Cargo.toml");
const CAPI_CMAKE: &str = include_str!("../capi/yakogl_capi.cmake");
const ROOT_CMAKE: &str = include_str!("../CMakeLists.txt");
const ZEPHYR_CMAKE: &str = include_str!("../zephyr/CMakeLists.txt");
const BAREMETAL_MK: &str = include_str!("../baremetal.mk");
const MALI_GLMARK2_CMAKE: &str = include_str!("../tools/hostharness/glmark2/mali/CMakeLists.txt");

// Where a name was found, for the messages.
const FROM_CAPI_CMAKE: &str = "yakogl_capi.cmake";
const FROM_CAPI_CMAKE_OSAL: &str = "yakogl_capi.cmake (OSAL)";
const FROM_CAPI_CMAKE_GPU: &str = "yakogl_capi.cmake (GPU)";
const FROM_ROOT_CMAKE: &str = "CMakeLists.txt";
const FROM_ZEPHYR_CMAKE: &str = "zephyr's CMakeLists.txt";
const FROM_BAREMETAL_MK: &str = "baremetal.mk";
const FROM_MALI_GLMARK2: &str = "the Mali glmark2 harness's CMakeLists.txt";

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The `[features]` table of a manifest: key -> the value's text.
fn features_table(manifest: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[features]";
        } else if inside && !line.starts_with('#') {
            if let Some((k, v)) = line.split_once('=') {
                out.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    out
}

/// Every `<name>` of "the crate's `<name>` feature" in a CMake file; the
/// phrase may wrap onto the next comment line and the backticks are optional.
fn crate_feature_mentions(text: &str) -> BTreeSet<String> {
    const MARK: &str = "the crate's";
    let filler = |c: char| c.is_whitespace() || c == '#' || c == '`';
    let mut out = BTreeSet::new();
    for (at, _) in text.match_indices(MARK) {
        let rest = text[at + MARK.len()..].trim_start_matches(filler);
        let len =
            rest.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
        if len > 0 && rest[len..].trim_start_matches(filler).starts_with("feature") {
            out.insert(rest[..len].to_string());
        }
    }
    out
}

/// What yakogl_add_capi_archive() appends to its feature list.
struct CapiCmake {
    /// The literals of `list(APPEND _features "<literal>")`, unexpanded.
    appended: BTreeSet<String>,
    /// `if(<VARIABLE>)` -> the feature appended directly under it.
    switches: BTreeMap<String, String>,
    /// The variables whose value an `if()` of yakogl_add_rust_archive() tests
    /// to append to the environment cargo is run with (empty if the cargo
    /// command line no longer takes that environment).
    env_switches: BTreeSet<String>,
}

fn scan_capi_cmake(text: &str) -> CapiCmake {
    const APPEND: &str = "list(APPEND _features \"";
    const APPEND_ENV: &str = "list(APPEND _env ";
    const CARGO_WITH_ENV: &str = "-E env ${_env} \"${_cargo}\" ${_args}";
    let mut scan = CapiCmake { appended: BTreeSet::new(), switches: BTreeMap::new(), env_switches: BTreeSet::new() };
    let env_reaches_cargo = text.lines().map(str::trim).any(|l| !l.starts_with('#') && l.contains(CARGO_WITH_ENV));
    let mut in_rust_archive = false;
    // The conditions of the open if() blocks, innermost last ("" once an
    // else/elseif has been passed: the branch is no longer the bare switch).
    let mut open: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(function) = line.strip_prefix("function(") {
            in_rust_archive = function.starts_with("yakogl_add_rust_archive");
        } else if line.starts_with("endfunction(") {
            in_rust_archive = false;
        } else if line.starts_with(APPEND_ENV) {
            if let Some(cond) = open.last().filter(|_| in_rust_archive && env_reaches_cargo) {
                // `DEFINED <X>` alone does not tell ON from OFF.
                let mut previous = "";
                for word in cond.split(|c: char| c.is_whitespace() || "()\"".contains(c)).filter(|w| !w.is_empty()) {
                    if previous != "DEFINED" {
                        scan.env_switches.insert(word.to_string());
                    }
                    previous = word;
                }
            }
        } else if let Some(cond) = line.strip_prefix("if(") {
            open.push(cond.trim_end_matches(')').to_string());
        } else if line.starts_with("elseif(") || line.starts_with("else(") {
            if let Some(top) = open.last_mut() {
                top.clear();
            }
        } else if line.starts_with("endif(") {
            open.pop();
        } else if let Some(rest) = line.strip_prefix(APPEND) {
            let literal = rest.split('"').next().unwrap_or("").to_string();
            if let Some(var) = open.last().filter(|c| {
                !c.is_empty() && c.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            }) {
                scan.switches.insert(var.clone(), literal.clone());
            }
            scan.appended.insert(literal);
        }
    }
    scan
}

/// The words after `marker` up to the closing parenthesis, on each line that
/// starts with it (`set_property(CACHE YAKOGL_OSAL PROPERTY STRINGS a b c)`).
fn words_after(text: &str, marker: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix(marker) {
            let rest = rest.split(')').next().unwrap_or("");
            out.extend(rest.split_whitespace().map(|w| w.trim_matches('"').to_string()).filter(|w| is_name(w)));
        }
    }
    out
}

/// The feature names each build path passes: (where it comes from, name).
fn passed() -> Vec<(&'static str, String)> {
    let (capi_cmake, root, zephyr) = (CAPI_CMAKE, ROOT_CMAKE, ZEPHYR_CMAKE);
    let mut out: Vec<(&'static str, String)> = Vec::new();

    // The values of yakogl_add_capi_archive()'s OSAL and GPU arguments: the
    // root build's cache choices, the Zephyr build's literals, and the list
    // the function itself accepts.
    let mut osals = words_after(root, "set_property(CACHE YAKOGL_OSAL PROPERTY STRINGS");
    osals.extend(words_after(zephyr, "OSAL "));
    let mut gpus = words_after(root, "set_property(CACHE YAKOGL_GPU PROPERTY STRINGS");
    gpus.extend(words_after(zephyr, "set(YAKOGL_GPU "));
    for line in capi_cmake.lines().filter(|l| l.contains("A_GPU MATCHES \"^(")) {
        let list = line.split("\"^(").nth(1).and_then(|r| r.split(")$\"").next()).unwrap_or("");
        gpus.extend(list.split('|').map(str::to_string));
    }
    assert!(osals.len() >= 3 && osals.contains("zephyr"), "the OSAL values were not found: {osals:?}");
    assert!(gpus.len() >= 4 && gpus.contains("powervr"), "the GPU values were not found: {gpus:?}");

    for literal in scan_capi_cmake(capi_cmake).appended {
        if let Some(prefix) = literal.strip_suffix("${A_OSAL}") {
            out.extend(osals.iter().map(|v| (FROM_CAPI_CMAKE_OSAL, format!("{prefix}{v}"))));
        } else if let Some(prefix) = literal.strip_suffix("${A_GPU}") {
            out.extend(gpus.iter().map(|v| (FROM_CAPI_CMAKE_GPU, format!("{prefix}{v}"))));
        } else {
            // A new `${...}` shape lands here and fails as "not a feature
            // name": teach this test its values.
            out.push((FROM_CAPI_CMAKE, literal));
        }
    }
    out.extend(crate_feature_mentions(root).into_iter().map(|n| (FROM_ROOT_CMAKE, n)));
    out.extend(crate_feature_mentions(zephyr).into_iter().map(|n| (FROM_ZEPHYR_CMAKE, n)));
    for line in BAREMETAL_MK.lines() {
        if let Some(list) = line.trim().strip_prefix("CARGO_FEATURES :=") {
            // `$(CARGO_FEATURES)` is the list so far.
            out.extend(
                list.split(',')
                    .map(str::trim)
                    .filter(|n| *n != "$(CARGO_FEATURES)")
                    .map(|n| (FROM_BAREMETAL_MK, n.to_string())),
            );
        }
    }
    for line in MALI_GLMARK2_CMAKE.lines().map(str::trim) {
        if let Some(list) = line.strip_prefix("FEATURES ") {
            out.extend(list.split_whitespace().map(|n| (FROM_MALI_GLMARK2, n.to_string())));
        }
    }
    out
}

#[test]
fn every_feature_a_build_path_passes_is_forwarded() {
    let capi = features_table(CAPI_MANIFEST);
    let passed = passed();
    // Each source was really read: a renamed variable must not turn the test
    // into one that checks nothing.
    for (source, at_least) in [
        (FROM_CAPI_CMAKE, 8),
        (FROM_CAPI_CMAKE_OSAL, 3),
        (FROM_CAPI_CMAKE_GPU, 4),
        (FROM_ROOT_CMAKE, 5),
        (FROM_ZEPHYR_CMAKE, 4),
        (FROM_BAREMETAL_MK, 5),
        (FROM_MALI_GLMARK2, 5),
    ] {
        let n = passed.iter().filter(|(s, _)| *s == source).count();
        assert!(
            n >= at_least,
            "{source}: {n} feature name(s) found, at least {at_least} expected; has its shape changed?"
        );
    }
    let mut missing = Vec::new();
    for (source, name) in &passed {
        if !is_name(name) {
            missing.push(format!("{source}: `{name}` is not a feature name this test can resolve"));
            continue;
        }
        match capi.get(name) {
            None => missing.push(format!("{source} passes `{name}`, which capi/Cargo.toml's [features] does not have")),
            // gl-test-runner is capi's own (an optional dependency); every
            // other one is the yakogl crate's feature of the same name.
            Some(v) if v.contains("\"dep:") => {}
            Some(v) if *v == format!("[\"yakogl/{name}\"]") => {}
            Some(v) => missing.push(format!("capi/Cargo.toml: `{name} = {v}` does not forward to yakogl/{name}")),
        }
    }
    assert!(
        missing.is_empty(),
        "add `name = [\"yakogl/name\"]` to capi/Cargo.toml's [features]:\n{}",
        missing.join("\n")
    );
}

/// The `set(YAKOGL_<X> ON)` switches of `zephyr`, and what is wrong with each
/// that does not reach cargo through `capi_cmake`: as a forwarded feature, or
/// as a variable of cargo's environment.
fn zephyr_switches(zephyr: &str, capi_cmake: &str, capi: &BTreeMap<String, String>) -> (BTreeSet<String>, Vec<String>) {
    let scan = scan_capi_cmake(capi_cmake);
    let mut seen = BTreeSet::new();
    let mut faults = Vec::new();
    for line in zephyr.lines().map(str::trim) {
        let Some(var) = line.strip_prefix("set(YAKOGL_").and_then(|r| r.strip_suffix(" ON)")) else { continue };
        seen.insert(var.to_string());
        let global = format!("YAKOGL_{var}");
        match scan.switches.get(&global).or_else(|| scan.switches.get(&format!("A_{var}"))) {
            Some(feature) if !capi.contains_key(feature) => {
                faults.push(format!("{global} passes `{feature}`, which capi/Cargo.toml's [features] does not have"))
            }
            Some(_) => {}
            None if scan.env_switches.contains(&global) => {}
            None => faults.push(format!(
                "zephyr/CMakeLists.txt sets {global}, which yakogl_capi.cmake turns into neither a feature \
                 nor a variable of cargo's environment"
            )),
        }
    }
    (seen, faults)
}

/// The Kconfig mapping: zephyr/CMakeLists.txt turns a Kconfig symbol into
/// `set(YAKOGL_<X> ON)`, and that only reaches cargo when yakogl_capi.cmake
/// has an `if()` on it (or, for the one passed as an argument, `if(A_<X>)`)
/// that appends a forwarded feature or a variable of cargo's environment.
#[test]
fn every_zephyr_switch_reaches_cargo() {
    let (seen, faults) = zephyr_switches(ZEPHYR_CMAKE, CAPI_CMAKE, &features_table(CAPI_MANIFEST));
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    for var in ["NO_SHADER_TABLE", "REPORT_ES2", "TEST_KNOBS", "GL_TEST_RUNNER", "PVR_INSTANCE_DIVISOR", "VIVANTE_ST"] {
        assert!(seen.contains(var), "zephyr/CMakeLists.txt no longer sets YAKOGL_{var}: {seen:?}");
    }
}

/// A switch yakogl_capi.cmake does not consume is a fault.
#[test]
fn a_zephyr_switch_nothing_consumes_is_found() {
    let zephyr = "
        set(YAKOGL_AS_FEATURE ON)
        set(YAKOGL_AS_ENV ON)
        set(YAKOGL_NOTHING ON)
        set(YAKOGL_ONLY_DEFINED ON)
        set(YAKOGL_LOST_ENV ON)
    ";
    let cmake = "
        function(yakogl_add_capi_archive)
          if(YAKOGL_AS_FEATURE)
            list(APPEND _features \"as-feature\")
          endif()
          # not in the function that runs cargo
          if(YAKOGL_LOST_ENV)
            list(APPEND _env \"LOST=y\")
          endif()
        endfunction()
        function(yakogl_add_rust_archive)
          # if(YAKOGL_NOTHING)
          if(DEFINED YAKOGL_AS_ENV AND NOT YAKOGL_AS_ENV)
            list(APPEND _env \"AS_ENV=n\")
          endif()
          if(DEFINED YAKOGL_ONLY_DEFINED)
            list(APPEND _env \"ONLY_DEFINED=y\")
          endif()
          add_custom_command(COMMAND ${CMAKE_COMMAND} -E env ${_env} \"${_cargo}\" ${_args})
        endfunction()
    ";
    let capi = features_table("[features]\nas-feature = [\"yakogl/as-feature\"]\n");
    let unconsumed = |cmake: &str| -> Vec<String> {
        let (_, faults) = zephyr_switches(zephyr, cmake, &capi);
        faults
            .iter()
            .filter_map(|f| f.split_whitespace().find(|w| w.starts_with("YAKOGL_")))
            .map(|w| w.trim_end_matches(',').to_string())
            .collect()
    };
    assert_eq!(unconsumed(cmake), ["YAKOGL_NOTHING", "YAKOGL_ONLY_DEFINED", "YAKOGL_LOST_ENV"]);
    // cargo run without that environment: the variable does not reach it.
    let dropped = cmake.replace("-E env ${_env} ", "");
    assert_eq!(unconsumed(&dropped), ["YAKOGL_AS_ENV", "YAKOGL_NOTHING", "YAKOGL_ONLY_DEFINED", "YAKOGL_LOST_ENV"]);
}

/// The opt-in ES 3.0 features by name: each has a CMake option and none is
/// in a default build, so nothing else notices one that is not forwarded.
#[test]
fn the_opt_in_es3_features_are_forwarded() {
    let capi = features_table(CAPI_MANIFEST);
    let root = features_table(ROOT_MANIFEST);
    for name in ["msaa-fbo", "color-buffer-float", "pvr-instance-divisor", "vivante-st"] {
        assert!(root.contains_key(name), "the yakogl crate has no feature `{name}`");
        assert_eq!(
            capi.get(name).map(String::as_str),
            Some(format!("[\"yakogl/{name}\"]").as_str()),
            "capi/Cargo.toml: {name}"
        );
    }
}

/// The scanners on a fixture: an unforwarded name is found, in each shape.
#[test]
fn the_scanners_find_the_names() {
    let cmake = "
        if(A_OSAL)
          list(APPEND _features \"osal-${A_OSAL}\")
        endif()
        if(A_SHADERC STREQUAL \"online\")
          list(APPEND _features \"shaderc-online\")
        else()
          list(APPEND _features \"mesa-reference-table\")
        endif()
        if(A_NO_SHADER_TABLE)
          if(NOT A_SHADERC STREQUAL \"online\")
            message(FATAL_ERROR \"no\")
          endif()
          list(APPEND _features \"no-shader-table\")
        endif()
        # The new one (the crate's
        # `brand-new` feature), a global too.
        if(YAKOGL_BRAND_NEW)
          list(APPEND _features \"brand-new\")
        endif()
        option(YAKOGL_OTHER \"another (the crate's other-one feature)\" OFF)
        # (the crate's `gpu-<name>`.
    ";
    let scan = scan_capi_cmake(cmake);
    let appended: Vec<&str> = scan.appended.iter().map(String::as_str).collect();
    assert_eq!(appended, ["brand-new", "mesa-reference-table", "no-shader-table", "osal-${A_OSAL}", "shaderc-online"]);
    let switches: Vec<(&str, &str)> = scan.switches.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(
        switches,
        [("A_NO_SHADER_TABLE", "no-shader-table"), ("A_OSAL", "osal-${A_OSAL}"), ("YAKOGL_BRAND_NEW", "brand-new")]
    );
    let mentions: Vec<String> = crate_feature_mentions(cmake).into_iter().collect();
    assert_eq!(mentions, ["brand-new", "other-one"]);
    let table =
        features_table("[package]\nname = \"x\"\n[features]\n# c\na-b = [\"yakogl/a-b\"]\n[dependencies]\ny = \"1\"\n");
    assert_eq!(table.into_iter().collect::<Vec<_>>(), [("a-b".to_string(), "[\"yakogl/a-b\"]".to_string())]);
    let words = words_after(
        "  set_property(CACHE X PROPERTY STRINGS zephyr linux)\n# set_property(CACHE X PROPERTY STRINGS no)\n",
        "set_property(CACHE X PROPERTY STRINGS",
    );
    assert_eq!(words.into_iter().collect::<Vec<_>>(), ["linux", "zephyr"]);
}
