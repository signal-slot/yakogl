// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `Defect(IrIndex)` of `nir_fs::operand` (plan #326, item
//! fix-irindex-defect; docs/notes/mali-deqp-defects.md section 8) and its
//! Mesa 26.2.1 references `tools/mali/testdata/deqp_defects_irindex_*`.
//!
//! HOST-ONLY measure of the whole dEQP-GLES2 tree at 0c28e762
//! (`tools/mali/deqp-host-measure.sh --cases tools/cts/gles2-mustpass.txt`):
//! four cases stopped at `Defect(IrIndex)`, all at one site, `operand`'s
//! read of a `nir_fs::Leaf::IntLane` (an int uniform's float alone) that a lone
//! product reads before the colour's store makes it:
//!
//! | case (`dEQP-GLES2.functional.`) | lane | reference |
//! |---|---|---|
//! | `shaders.random.comparison_ops.fragment.19` | `d.z * float(f)` | **`deqp_defects_irindex_cmp19`** |
//! | `shaders.random.scalar_conversion.fragment.19` | `d.z * float(f * 1)` | the same shape ([`SC19_FS`]) |
//! | `shaders.random.scalar_conversion.combined.19` | as `.fragment.19` | the same shape ([`SC19_FS`], [`SC19_COMBINED_VS`]) |
//! | `fragment_ops.interaction.basic_shader.77` | `float(c) * a.x` | **`deqp_defects_irindex_basic77`** |
//!
//! Mesa keeps that product fp32 (`S32_TO_F32 r0, u2.w0`, `FMA.f32 r0, r2^,
//! r0^, 0x0.neg`, then the narrowing), a form the fp16 pair route has no
//! lowering for. The site now refuses it by name ([`FS_OPERAND`]); the
//! byte-compares stay ignored until that fp32 product is lowered.
//!
//! The references were drawn with `tools/mali/deqp_ref.sh <in>.vert <in>.frag
//! tools/mali/testdata/deqp_defects_irindex_<name> --instrument shim`
//! (`$CONNECTED_DEPS_DIR/mesa-shim`) from the measure's programs, and their
//! `.nir.sha` with `tools/mali/nir_refs.sh 'deqp_defects_irindex_*'`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_irdefect
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The refusal the site gives now, the whole `MaliError` message.
const FS_OPERAND: &str = "Valhall: a fragment shader operand of a form or in a place no reference draws (a lane alone first in a sum, a uniform first) is not lowered yet";

/// What the site gave before the fix.
const DEFECT: &str = "Valhall back end defect: an invariant of the pipeline did not hold (IrIndex)";

/// The `deqp_defects_irindex_*` references refused with [`FS_OPERAND`].
const REFUSED: &[&str] = &["cmp19"];

/// The references byte-equal now: `basic77` since its constant float
/// `if`-conditions fold before the walks (issue #11309, cfdead.rs through
/// `nir::fold_f32`).
const MATCHED: &[&str] = &["basic77"];

/// The fragment shader of `shaders.random.scalar_conversion.fragment.19`
/// and `.combined.19` as dEQP-GLES2 (VK-GL-CTS 93bca01) writes it, verbatim
/// from the measure's `.qpa` (SPDX-FileCopyrightText: The Khronos Group
/// Inc., Apache-2.0). `.fragment.19`'s vertex shader is `cmp19`'s.
const SC19_FS: &str = r#"precision mediump float;
const float a = float(0.5) * float(int(2));
const bool c = ((bool(0.0)));
varying mediump vec4 d;
const int e = int(float(2.0) - a);
uniform mediump int f;
varying mediump float g;
const bool h = bool((bool(e)));
const int i = -1;
const float j = float(-8.25) + float(7.0) + float(false) * float(1.5);

void main()
{
	gl_FragColor = (vec4(g, 1.0, j, a) * vec4(-2, i, h, g));
	gl_FragColor = gl_FragColor * gl_FragColor;
	int b = (f * e);
	gl_FragColor = d * vec4(-0.0, c, b, int(a));
}
"#;

/// The vertex shader of `shaders.random.scalar_conversion.combined.19`, as
/// [`SC19_FS`].
const SC19_COMBINED_VS: &str = r#"attribute vec4 dEQP_Position;
const float m = 2.25 * 1.0 * (float(-1));
const bool n = true;
const int o = (4) - -4 * int(1);
const int p = int(1) + int(bool(false));
const bool q = n;
uniform mediump vec4 r;
const int s = o + -7;
const float t = float(-84.0) * -0.25 * 0.5;
varying mediump vec4 d;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = float(p) * -1.5 * (-0.25);
	d = (vec4(n, -0.25, 0, g)) * vec4(int(-1.0), 1.25, 1.75, 0.75);
	vec4 l = vec4(-1.0, -7.5, t, -5.5) - vec4(-6.0, s, -1.5, -2.0) + r;
	vec4 k = vec4(int(q) + p, int(m) - o, m, (bool(n)));
	k = vec4(float(-3.5), int(3.0), float(-6.5), m) + (l);
	k = k;
	d = ((d));
}
"#;

#[test]
#[ignore = "refused: a fragment shader operand of a form no reference draws (an int uniform's float in a lone product, Mesa's FMA.f32; was Defect(IrIndex)); pinned by refusals_pinned"]
fn irindex_cmp19() {
    mali_ref::assert_matches("deqp_defects_irindex_cmp19");
}

#[test]
fn irindex_basic77() {
    mali_ref::assert_matches("deqp_defects_irindex_basic77");
}

/// Each of [`REFUSED`] is refused with exactly [`FS_OPERAND`], and
/// [`REFUSED`] with [`MATCHED`] names every `deqp_defects_irindex_*`
/// reference on disk. A lowering flips
/// this test: the reference that compiles is named.
#[test]
fn refusals_pinned() {
    let mut on_disk: Vec<String> = std::fs::read_dir("tools/mali/testdata")
        .expect("tools/mali/testdata")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("deqp_defects_irindex_")?.strip_suffix(".expect.json").map(str::to_string))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = REFUSED.iter().chain(MATCHED).copied().collect();
    listed.sort_unstable();
    assert_eq!(on_disk, listed, "a deqp_defects_irindex_* reference has no test here");
    let mut changed = Vec::new();
    for name in REFUSED {
        let r = mali_ref::Reference::load(&format!("deqp_defects_irindex_{name}"));
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(_) => changed.push(format!("{name}: now compiles; remove its #[ignore] and its pin")),
            Err(e) if e != FS_OPERAND => changed.push(format!("{name}: the refusal changed to {e:?}")),
            Err(_) => {}
        }
    }
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// No measured case's pair returns `Defect(IrIndex)`: the two references'
/// pairs and the two `scalar_conversion` pairs.
#[test]
fn no_measured_case_is_a_defect() {
    let cmp19 = mali_ref::Reference::load("deqp_defects_irindex_cmp19");
    let basic77 = mali_ref::Reference::load("deqp_defects_irindex_basic77");
    let pairs: [(&str, &str, &str); 4] = [
        ("comparison_ops.fragment.19", &cmp19.vs, &cmp19.fs),
        ("scalar_conversion.fragment.19", &cmp19.vs, SC19_FS),
        ("scalar_conversion.combined.19", SC19_COMBINED_VS, SC19_FS),
        ("interaction.basic_shader.77", &basic77.vs, &basic77.fs),
    ];
    for (case, vs, fs) in pairs {
        match mali_ref::compile_pair(vs, fs) {
            Ok(_) => {}
            Err(e) => assert_ne!(e, DEFECT, "{case}: still Defect(IrIndex)"),
        }
    }
}
