// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2.functional.shaders.random.all_features.vertex.62 ran out of
//! the compiler's scratch arena (plan #543, item vs62-scratch; Mali issue
//! #20). On the NanoPC-T6 at 78864907 it was refused at the link as "a
//! varying lane computed from no attribute"
//! (tools/cts/log/2026-12-18-t6-gles2-78864907-base); at 9eaa091b its vertex
//! shader's own compile stopped with "this vertex shader does not fit the
//! scratch arena (0 bytes left)", errno -28
//! (tools/cts/log/2026-12-19-t6-gles2-9eaa091b-after).
//!
//! The vertex build (nir/build.rs `build`) walks a shader up to four times:
//! the walk, then, when that is refused as `VaryingNotFromAttribute` for a
//! shader alone, a probe walk without the pair check and a walk for a
//! fragment shader that reads nothing, and a numbering walk after a late
//! fold. Only one program is kept, but each walk's node table and per-node
//! tables stayed in the arena. 4d80dde (the fragment walk's node table holds
//! terrain fs 1637) raised `MAX_NODES` from 1536 to 2048, which made each
//! walk about 727 KB; this shader takes all four walks, and the register
//! allocation's tables no longer fitted in the 4 MiB. A walk that is not
//! kept gives its scratch back now.
//!
//! The pair is dEQP-GLES2's (VK-GL-CTS 93bca01) verbatim, 3190 bytes of
//! vertex shader as the board's refusal line counts them (SPDX-FileCopyrightText:
//! The Khronos Group Inc., Apache-2.0). No program moves, so there is no new
//! reference: the vertex shader compiles again, and the program stays refused
//! at the link as at 78864907, a gap and not the arena.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_vs62_scratch
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// The vertex shader of `shaders.random.all_features.vertex.62`.
const VS: &str = r#"attribute vec4 dEQP_Position;
bool a = (bvec2(log2(2.0), tan(float(0)))).r;
attribute float b;
int d = ivec3(float(int(2.0)), int(-2.75) >= int(-3), int(-9.0)).st.s;
const float f = 4.0;
const float g = float(int(0) + int(-7.0) * int(1)) * exp2(vec3(-2.5, 2.75, 0).rbg).y;
float h = vec4(vec4(true, bool(1), int(-1), int(f)) == vec4(true, float(2.75), float(-0.25), int(3)), 15 * int(12) * ivec2(g, 5).y, float(-9.5), int(g) * int(g) * int(int(true))).z;
uniform mediump int i;
const ivec2 j = (ivec2(float(-2.0), 7)) * ivec4(1.0, 11, g, true).xw.rg - (ivec3(5, -1.0, 14)).rg.gr;
const float k = float(vec4(false, false, -7.25, -14).zwy.r) + 8.0;
const int aa = ((int(-12.0) + 7)) * ivec3(g, 1, bool(1)).ts.x;
uniform mediump int z;
int y = ivec4(-3.75 <= k + 0.001, vec4(12, true, k, true).x, ivec3(-1.25, true, -1.0) != ivec3(true, f, false), ivec2(g, 11).g).abrg.q;
attribute float x;
const float w = (sqrt(vec2(14, 12.25)) * (vec2(aa, -1.25))).g;
int v = 3 * ivec4(-1, w, true, aa).abrg.rabg.w;
const float u = ((float(5.5) * 1.0) + (vec4(-6, k, aa, 2.0)).r);
const float t = exp2(float(int(-2) * int(true) * 1));
const float s = (float(1.25));
vec4 r = vec4(ivec2(aa, w).y - (int(-8) * 1), g, ivec3(int(-1) >= int(-2), aa, aa <= 0).t, float(int(bool(1.0))) > float(int(-8)) - vec2(-5.0, w).s);
const float q = k * sqrt(1.0) + -0.25 * exp2(log2(float(2.0)));
attribute vec4 p;
const int o = int(ivec3(-1.0, -10, aa).sp.xy.x);
const float n = float(log(t - float(-78.25)) + 0.001 >= float(float(6.5) + float(-1)));
const float m = sqrt(exp2((3.0 - float(3.0))));
attribute vec3 l;
const int ak = (ivec4(t, g, true, 2).gar).zy.y;
const ivec3 aj = (ivec3(float(-2.5) <= float(ak) + 0.001, float(aa) * float(false), float(8.0)) + ivec4(float(o), int(16), -5, float(true)).stp);
const ivec2 ai = ivec3(u, log2(vec4(g, false, -1.0, ak).a), vec2(false, -1.0).y <= sqrt(n) + 0.001).st;
uniform mediump float ah;
attribute float ag;
attribute float af;
const bool ae = float((m)) < k - (vec3(o, -5.25, s)).t;
const ivec3 ac = ivec3((int(f) * int(1.0)), bool(cos(float(0))), (int(ae) - ak)) - ivec3((-24.0) * exp2(-2.0), int(ak + o), (int(o) * aa));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = atan(vec4(0.625, ae, -2.625, 0.5).zwxy * vec4(float(k), float(-1.25), float(-1.5), -0.5) * vec4(atan(float(n)), float(int(-1)), tan(float(u)), 0));
	int al = (int(ag));
	if ((int(-4) - al - 4) >= o)
	{
		int ad = aa - al + ((j).s);
		al = y;
		v = ak;
		(aj.rb * ai).y < (ivec2(ah, y) - ivec2(-5.0, ag)).r * ((ivec2(true, ae))).x;
		v_color = sin(sqrt((vec4(af, d, ae, ad)))).wzyx;
		int ab = ((-10 * d)) * o;
		ab = ac.x;
	}
	{
		if (sqrt(acos((m))) + 0.001 >= exp2(float(int(aa)) - vec2(true, -5.875).y))
			r = (vec4(h, -39.625, z, y) + vec4(x, 0, 3, w)) * vec4(float(v) * u, sqrt(float(t)), s * float(a), float(float(-1.5))) - r;
		else 
			v_color = vec4(q, 0, 0.25, 1.0).bgra.sptq * p.xyzw.zxwy * vec4(o + int(n) + (int(2)), (b) + acos(m), asin(float(-2.625) + b), l.z + (float(d)));
	}
	int e = int(((g * k)));
	int c = j.g;
	if (i < 4 * (c - 1))
		a = ivec3(float(h) * -1.25, b, 8.0) + ivec3(g, f, (float(e))) != ((ivec4(b, d, c, b)).yxz);
	(false);
}
"#;

/// Its fragment shader.
const FS: &str = r#"precision mediump float;
varying mediump vec4 v_color;

void main()
{
	gl_FragColor = v_color;
}
"#;

/// The text of a refusal for want of scratch (store.rs, codegen.rs `Which::Scratch`).
const SCRATCH: &str = "scratch arena";

#[test]
fn the_vertex_shader_fits_the_scratch_arena() {
    let r = mali_ref::route(VS, FS);
    assert_eq!(r.vs, Ok(()), "the vertex shader's own compile");
    assert_eq!(r.fs, Ok(()), "the fragment shader's own compile");
    if let Err(e) = &r.program {
        assert!(!e.log.contains(SCRATCH), "the program is refused for want of scratch: {e:?}");
        assert!(e.log.ends_with("is not lowered yet)"), "a refusal other than a gap: {e:?}");
    }
}
