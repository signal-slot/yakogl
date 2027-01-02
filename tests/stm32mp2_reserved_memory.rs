// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The STM32MP257F-DK board overlays' `reserved-memory` nodes do not overlap
//! each other, do not run into the image, and do not straddle the end of the
//! kernel's virtual window; a node a driver maps 1:1 does not lie in that
//! window at all (docs/notes/stm32mp257f-dk-glmark2.md section 1).
//!
//! Why: the overlays give these regions fixed addresses, chosen by hand. Two
//! that overlap give one piece of memory two owners. A node across the window's
//! end lies half in the range the kernel places its mappings in and half
//! outside it. A 1:1 mapping (K_MEM_DIRECT_MAP) takes the virtual addresses
//! equal to the physical ones, and inside the window those can already be
//! taken: Zephyr places the GPU carve-out's mapping at the top of the window
//! (the glmark2 conf's comment). This test finds all of these on the host,
//! before a board run does.
//!
//! Mapped 1:1: the LTDC driver's frame buffer, and no other node
//! (driver/drivers/display/display_yakogl_stm32_ltdc.c, ltdc_init). It is the
//! node `/chosen yakogl,ltdc-fb` names, which is how the driver finds it; the
//! test reads that property from the overlay and the files it includes with
//! `#include "..."`. The GPU's `memory-region` is mapped wherever the kernel
//! has room in the window (driver/src/vivante/gc_render.c, map_carveout), so
//! it is not one.
//!
//! The bounds are the note's section 1 table:
//! - the image is `zephyr,sram` at 0xa0000000, 256 MiB (to 0xb0000000);
//! - the kernel's virtual window starts at 0xa0000000 and is
//!   `CONFIG_KERNEL_VM_SIZE` long, read from the `.conf` beside the overlay
//!   (the glmark2 conf: 0x1f000000, so the window ends at 0xbf000000 where
//!   `ltdc_fb` starts). A node that is not mapped 1:1 may lie wholly inside or
//!   wholly outside the window, never across its end; the 1:1 node may only
//!   lie wholly outside. The gl_test image's confs set no such line, so it is
//!   checked with the default its build gets (GL_TEST_DEFAULT_VM_SIZE); a line
//!   in one of them wins. Any other overlay without that conf line has no
//!   window to check.
//!
//! The overlays are read as text; the parser knows `reg = <addr size>` with
//! one address cell and one size cell, numbers as hex or decimal, and the
//! `DT_SIZE_K(n)` / `DT_SIZE_M(n)` / `DT_SIZE_G(n)` macros.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table

use std::path::{Path, PathBuf};

const IMAGE_BASE: u64 = 0xa000_0000;
const IMAGE_END: u64 = 0xb000_0000;

/// `CONFIG_KERNEL_VM_SIZE` of the DK's gl_test image when no conf sets it. Not
/// Zephyr's own default (0x800000, kernel/Kconfig.vm at the revision west.yml
/// pins; its ARM64 and STM32MP2 Kconfig files give none): the image's Vivante
/// driver (CONFIG_YAKOGL_DRV_GPU_VIVANTE,
/// driver/zephyr/lib/board/stm32mp2/app.conf) raises it with a `configdefault`
/// in driver/zephyr/Kconfig.
const GL_TEST_DEFAULT_VM_SIZE: u64 = 0x1000_0000;

#[derive(Debug, Clone, PartialEq)]
struct Node {
    labels: Vec<String>,
    name: String,
    start: u64,
    size: u64,
}

impl Node {
    fn end(&self) -> u64 {
        self.start + self.size
    }
}

fn strip_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i..].find("*/") {
            Some(j) => rest = &rest[i + j + 2..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")
}

fn number(t: &str) -> Result<u64, String> {
    let t = t.trim();
    for (m, mul) in [("DT_SIZE_K(", 1u64 << 10), ("DT_SIZE_M(", 1 << 20), ("DT_SIZE_G(", 1 << 30)] {
        if let Some(r) = t.strip_prefix(m) {
            let r = r.strip_suffix(')').ok_or(format!("bad macro `{t}`"))?;
            return Ok(number(r)? * mul);
        }
    }
    let r = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        u64::from_str_radix(h, 16)
    } else {
        t.parse()
    };
    r.map_err(|_| format!("bad number `{t}`"))
}

/// The children of every `reserved-memory { ... }` block of an overlay.
fn reserved_nodes(text: &str) -> Result<Vec<Node>, String> {
    let text = strip_comments(text);
    let b = text.as_bytes();
    let mut nodes = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("reserved-memory") {
        let at = from + i;
        from = at + "reserved-memory".len();
        let Some(open) = text[from..].find('{').map(|k| from + k) else {
            return Err("reserved-memory without a body".into());
        };
        if !text[from..open].trim().is_empty() {
            continue; // a reference such as `reserved-memory = <...>`, not a block
        }
        // Brace-match the block.
        let mut depth = 0;
        let mut close = None;
        for (k, &c) in b.iter().enumerate().skip(open) {
            match c {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(k);
                        break;
                    }
                }
                _ => {}
            }
        }
        let close = close.ok_or("unbalanced braces in reserved-memory")?;
        let body = &text[open + 1..close];
        // Each child: `header { ... };`, one level deep.
        let mut rest = body;
        while let Some(o) = rest.find('{') {
            let header = rest[..o].rsplit(';').next().unwrap().trim();
            let mut labels: Vec<String> = header.split(':').map(|p| p.trim().to_string()).collect();
            let name = labels.pop().unwrap();
            let c = rest[o..].find('}').ok_or("unbalanced child")? + o;
            let child = &rest[o + 1..c];
            rest = &rest[c + 1..];
            let Some(r) = child.find("reg") else { continue };
            let after = &child[r + 3..];
            let lt = after.find('<').ok_or(format!("{name}: reg without <"))?;
            let gt = after.find('>').ok_or(format!("{name}: reg without >"))?;
            let cells: Vec<&str> = after[lt + 1..gt].split_whitespace().collect();
            if cells.len() != 2 {
                return Err(format!("{name}: reg has {} cells, expected 2", cells.len()));
            }
            nodes.push(Node { labels, name, start: number(cells[0])?, size: number(cells[1])? });
        }
    }
    Ok(nodes)
}

/// An overlay's text with each `#include "..."` replaced by that file's, the
/// path taken from the including file's directory. `<...>` includes are
/// Zephyr's headers and stay out.
fn with_includes(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = String::new();
    for line in strip_comments(&text).lines() {
        match line.trim().strip_prefix("#include \"").and_then(|r| r.split('"').next()) {
            Some(inc) => out.push_str(&with_includes(&path.parent().unwrap().join(inc))?),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    Ok(out)
}

/// The label `/chosen yakogl,ltdc-fb` names: the node the LTDC driver maps 1:1.
/// The last assignment wins, as in the devicetree.
fn direct_mapped(text: &str) -> Option<String> {
    let text = strip_comments(text);
    let (_, after) = text.rsplit_once("yakogl,ltdc-fb")?;
    let value = after.trim_start().strip_prefix('=')?;
    let label = value.trim_start_matches(|c: char| c.is_whitespace() || c == '<').strip_prefix('&')?;
    Some(label.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect())
}

/// `CONFIG_KERNEL_VM_SIZE` of a conf text, if set.
fn vm_size(conf: &str) -> Option<u64> {
    conf.lines()
        .filter_map(|l| l.trim().strip_prefix("CONFIG_KERNEL_VM_SIZE="))
        .filter_map(|v| number(v.split('#').next().unwrap()).ok())
        .next_back()
}

/// The window size of the DK's gl_test image: its confs in the order Zephyr
/// merges them (samples/zephyr/gl_test/CMakeLists.txt adds the board layer's
/// app.conf as EXTRA_CONF_FILE, after boards/<board>.conf), else the default.
fn gl_test_vm_size(overlay: &Path) -> u64 {
    let confs = [
        root().join("driver/samples/zephyr/gl_test/prj.conf"),
        overlay.with_extension("conf"),
        root().join("driver/zephyr/lib/board/stm32mp2/app.conf"),
    ];
    let text: Vec<String> =
        confs.iter().map(|p| std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).collect();
    vm_size(&text.join("\n")).unwrap_or(GL_TEST_DEFAULT_VM_SIZE)
}

/// Every violation of the rules for one overlay.
fn check(nodes: &[Node], direct: Option<&str>, vm: Option<u64>) -> Vec<String> {
    let mut bad = Vec::new();
    // Without its node the 1:1 rule would apply to nothing.
    if let Some(d) = direct {
        if !nodes.iter().any(|n| n.labels.iter().any(|l| l == d)) {
            bad.push(format!("yakogl,ltdc-fb names &{d}, which is no reserved-memory node's label"));
        }
    }
    for (i, a) in nodes.iter().enumerate() {
        if a.size == 0 {
            bad.push(format!("{}: size 0", a.name));
        }
        if a.start < IMAGE_END && a.end() > IMAGE_BASE {
            bad.push(format!("{} overlaps the image {IMAGE_BASE:#x}-{IMAGE_END:#x}", a.name));
        }
        if let Some(vm) = vm {
            let wend = IMAGE_BASE + vm;
            if a.start < wend && a.end() > wend {
                bad.push(format!("{} crosses the VM window end {wend:#x}", a.name));
            }
            let is_direct = direct.is_some_and(|d| a.labels.iter().any(|l| l == d));
            if is_direct && a.start < wend && a.end() > IMAGE_BASE {
                bad.push(format!("{} is mapped 1:1 and overlaps the VM window {IMAGE_BASE:#x}-{wend:#x}", a.name));
            }
        }
        for b in &nodes[i + 1..] {
            if a.start < b.end() && b.start < a.end() {
                bad.push(format!("{} and {} overlap", a.name, b.name));
            }
        }
    }
    bad
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn dk_overlays() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let samples = root().join("driver").join("samples").join("zephyr");
    for d in std::fs::read_dir(&samples).unwrap().flatten() {
        let boards = d.path().join("boards");
        let Ok(rd) = std::fs::read_dir(&boards) else { continue };
        for f in rd.flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if n.starts_with("stm32mp257f_dk") && n.ends_with(".overlay") {
                v.push(f.path());
            }
        }
    }
    let lib = root().join("driver").join("zephyr").join("lib").join("board").join("stm32mp2");
    for f in std::fs::read_dir(&lib).unwrap().flatten() {
        if f.path().extension().is_some_and(|e| e == "overlay") {
            v.push(f.path());
        }
    }
    v.sort();
    v
}

#[test]
fn dk_overlays_reserved_memory_is_consistent() {
    let overlays = dk_overlays();
    assert!(!overlays.is_empty(), "no DK overlay found");
    let gl_test = root().join("driver/samples/zephyr/gl_test/boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay");
    assert!(overlays.contains(&gl_test), "no gl_test DK overlay found");
    let mut failures = Vec::new();
    for p in &overlays {
        let nodes =
            reserved_nodes(&std::fs::read_to_string(p).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let direct = direct_mapped(&with_includes(p).unwrap_or_else(|e| panic!("{e}")));
        let conf = Path::new(p).with_extension("conf");
        let vm = if *p == gl_test {
            Some(gl_test_vm_size(p))
        } else {
            std::fs::read_to_string(&conf).ok().and_then(|c| vm_size(&c))
        };
        for m in check(&nodes, direct.as_deref(), vm) {
            failures.push(format!("{}: {m}", p.display()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn parser_reads_nodes_and_macros() {
    let t = "/ { reserved-memory { /* c */ a: x@1 { reg = <0xb0000000 DT_SIZE_M(16)>; no-map; };\n\
             b: y@2 { reg = <0xbf000000 0x1000>; }; }; };";
    let n = reserved_nodes(t).unwrap();
    assert_eq!(n.len(), 2);
    assert_eq!((n[0].start, n[0].size), (0xb000_0000, 16 << 20));
    assert_eq!(n[1].name, "y@2");
}

#[test]
fn overlapping_nodes_are_rejected() {
    let t = "/ { reserved-memory {\n\
             a: x@b0000000 { reg = <0xb0000000 0x0f000000>; };\n\
             b: y@be000000 { reg = <0xbe000000 DT_SIZE_M(16)>; };\n\
             }; };";
    let bad = check(&reserved_nodes(t).unwrap(), None, None);
    assert!(bad.iter().any(|m| m.contains("overlap")), "{bad:?}");
}

#[test]
fn window_crossing_and_image_overlap_are_rejected() {
    // Window 0xa0000000 + 0x1f000000 ends at 0xbf000000; this node straddles it.
    let t = "reserved-memory { a: x@1 { reg = <0xbe800000 DT_SIZE_M(16)>; }; };";
    let bad = check(&reserved_nodes(t).unwrap(), None, Some(0x1f00_0000));
    assert!(bad.iter().any(|m| m.contains("crosses")), "{bad:?}");
    let t = "reserved-memory { a: x@1 { reg = <0xaff00000 DT_SIZE_M(2)>; }; };";
    let bad = check(&reserved_nodes(t).unwrap(), None, None);
    assert!(bad.iter().any(|m| m.contains("image")), "{bad:?}");
    // Adjacent nodes, one ending where the next starts, are fine.
    let t = "reserved-memory { a: x@1 { reg = <0xb0000000 0x0f000000>; };\n\
             b: y@2 { reg = <0xbf000000 DT_SIZE_M(16)>; }; };";
    assert!(check(&reserved_nodes(t).unwrap(), None, Some(0x1f00_0000)).is_empty());
}

#[test]
fn direct_mapped_node_inside_the_window_is_rejected() {
    // Both wholly inside the window 0xa0000000-0xbf000000; only `fb` is 1:1.
    let t = "/ { chosen { yakogl,ltdc-fb = &fb; };\n\
             reserved-memory { fb: x@b0000000 { reg = <0xb0000000 DT_SIZE_M(16)>; };\n\
             pool: y@b1000000 { reg = <0xb1000000 DT_SIZE_M(16)>; }; }; };";
    let direct = direct_mapped(t);
    assert_eq!(direct.as_deref(), Some("fb"));
    let bad = check(&reserved_nodes(t).unwrap(), direct.as_deref(), Some(0x1f00_0000));
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].starts_with("x@b0000000 is mapped 1:1"), "{bad:?}");
    // Starting where the window ends is outside it.
    let t = "reserved-memory { fb: x@bf000000 { reg = <0xbf000000 DT_SIZE_M(16)>; }; };";
    assert!(check(&reserved_nodes(t).unwrap(), Some("fb"), Some(0x1f00_0000)).is_empty());
    // A chosen label no node has is reported, not passed over.
    let bad = check(&reserved_nodes(t).unwrap(), Some("gone"), None);
    assert!(bad.iter().any(|m| m.contains("&gone")), "{bad:?}");
}

#[test]
fn direct_mapped_node_is_found_through_the_include() {
    // The glmark2 overlay has the node; the dtsi it includes has `chosen`.
    let p = root().join("driver/samples/zephyr/glmark2/boards/stm32mp257f_dk_stm32mp257fxx_a35.overlay");
    assert_eq!(direct_mapped(&with_includes(&p).unwrap()).as_deref(), Some("ltdc_fb"));
}
