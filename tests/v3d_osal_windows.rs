// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D OSALs' windows (src/osal/v3d_windows.h), which `z_map_phys` of
//! src/osal/zephyr_v3d.c and zephyr_v3d71.c looks up before it maps: an
//! exact repeat and a range inside a view get that view, a partial overlap
//! and other attributes do not, and a full table still answers what it
//! covers. No host build reaches the two OSALs, so the header is built and
//! run here as C.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_osal_windows
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]

use std::path::PathBuf;
use std::process::Command;

const CHECK: &str = r#"
#include <stdio.h>
#include "v3d_windows.h"

#define CHECK(c) do { if (!(c)) { printf("line %d: %s\n", __LINE__, #c); bad = 1; } } while (0)
#define RW 1u
#define OTHER 2u
#define P 0x40000000ull

static struct v3d_windows t;
static uint8_t view[0x10000];
static int bad;

int main(void)
{
	struct osal_gpu_mem a, b;
	const struct v3d_window *w;

	CHECK(v3d_windows_find(&t, P, 0x1000, RW) == NULL);
	w = v3d_windows_add(&t, P + 0x1000, 0x200000, 0x4000, RW, view);
	v3d_windows_answer(&t, w, P + 0x1010, 0x3000, &a);
	CHECK(a.cpu == view + 0x10 && a.gpu == 0x200010);
	CHECK(a.phys == P + 0x1010 && a.size == 0x3000 && a.impl != NULL);

	/* an exact repeat: the same view, a handle of its own */
	CHECK(v3d_windows_find(&t, P + 0x1010, 0x3000, RW) == w);
	v3d_windows_answer(&t, w, P + 0x1010, 0x3000, &b);
	CHECK(b.cpu == a.cpu && b.gpu == a.gpu && b.impl != NULL && b.impl != a.impl);

	/* inside the view, up to both its ends */
	CHECK(v3d_windows_find(&t, P + 0x2100, 0x200, RW) == w);
	CHECK(v3d_windows_find(&t, P + 0x1000, 0x4000, RW) == w);
	CHECK(v3d_windows_find(&t, P + 0x4fff, 1, RW) == w);
	v3d_windows_answer(&t, w, P + 0x2100, 0x200, &b);
	CHECK(b.cpu == view + 0x1100 && b.gpu == 0x201100);

	/* in part only: before the start, past the end, around, beside */
	CHECK(v3d_windows_find(&t, P, 0x2000, RW) == NULL);
	CHECK(v3d_windows_find(&t, P + 0x4000, 0x1001, RW) == NULL);
	CHECK(v3d_windows_find(&t, P, 0x6000, RW) == NULL);
	CHECK(v3d_windows_find(&t, P + 0x5000, 1, RW) == NULL);
	CHECK(v3d_windows_find(&t, P + 0x2000, UINT64_MAX, RW) == NULL);

	CHECK(v3d_windows_find(&t, P + 0x1010, 0x3000, OTHER) == NULL);

	CHECK(v3d_windows_cpu_of(&t, 0x200100, 0x100) == view + 0x100);
	CHECK(v3d_windows_cpu_of(&t, 0x203f00, 0x101) == NULL);

	/* the table full: nothing more fits, what is there still answers */
	for (uint32_t i = 1; i < V3D_WINDOWS; i++) {
		CHECK(!v3d_windows_full(&t));
		v3d_windows_add(&t, P + 0x100000ull * i, 0x200000 + 0x100000 * i, 0x1000, RW, NULL);
	}
	CHECK(v3d_windows_full(&t));
	CHECK(v3d_windows_find(&t, P + 0x900000000ull, 0x1000, RW) == NULL);
	CHECK(v3d_windows_say_full(&t));
	CHECK(!v3d_windows_say_full(&t));
	CHECK(v3d_windows_find(&t, P + 0x1010, 0x3000, RW) == &t.at[0]);
	w = v3d_windows_find(&t, P + 0x100000ull, 0x1000, RW);
	CHECK(w == &t.at[1]);
	v3d_windows_answer(&t, w, P + 0x100000ull, 0x1000, &b);
	CHECK(b.cpu == NULL && b.gpu == 0x300000);

	v3d_windows_reset(&t);
	CHECK(!v3d_windows_full(&t));
	CHECK(v3d_windows_find(&t, P + 0x1010, 0x3000, RW) == NULL);
	CHECK(v3d_windows_say_full(&t));
	return bad;
}
"#;

#[test]
fn a_covered_range_gets_the_view_that_exists() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_osal_windows");
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    let src = dir.join(format!("check-{}.c", std::process::id()));
    let exe = dir.join(format!("check-{}", std::process::id()));
    std::fs::write(&src, CHECK).expect("the source");
    /* the compiler's own temporary files next to the program */
    let st = Command::new("cc")
        .env("TMPDIR", &dir)
        .args(["-std=c11", "-O1", "-Wall", "-Wextra", "-Werror"])
        .arg(format!("-I{}", root.join("src/osal").display()))
        .arg(format!("-I{}", root.join("include").display()))
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .status()
        .expect("cc runs");
    assert!(st.success(), "the check builds");
    let out = Command::new(&exe).output().expect("the check runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&exe);
}
