/* dEQP-GLES2.functional.shaders.random.all_features.fragment.9 (VK-GL-CTS
 * 93bca018, Apache-2.0) reduced: the lines whose removal keeps it refused
 * before item fix-glsl-lane-widths and compiled after it: the GLSL passes
 * rewrite the stage, and builtin16 (nir_fs/fold.rs) read its constant
 * built-ins (sqrt(0.25), sqrt of a vec3) at the blanket four lanes. */
precision mediump float;
const vec4 a = vec4(float(1), int(-1.0), 1, true).wxzy.brag * vec4(ivec2(bool(true), 1).t, float(2.0) * float(-1) * sqrt(0.25), 0.5 + -8.0 + float(-26.0) * float(-0.25), ivec4(true, -1, -14, 5.0).ts.x);
const float b = float(sqrt(vec3(3.0, 5.5, 1.75) - vec3(3.0, 5.5, 1.5)) == (vec3(5.5, 3, -5.5) - vec3(5.5, 3, -6.0)));
const bool c = (bvec4(1, b, 1, 1).grba).yzx.x;
const float d = (float(vec3(-3.5, 10, b).r * vec3(7, -0.5, false).y));
const vec4 e = (vec4(-1.0, 7.0, -1.5, 4.625).rgba).grba * vec4(3.0 + float(-5.5) - float(-2.0), float(7.5 - float(8.0)), ivec2(-1.0, -1.0) == ivec2(-1.0, -1.0), 1);
vec4 f = (vec4(true, float(2), 1.5, float(-0.75)).tsqp.abrg);
varying mediump vec4 g;
const int o = 1;
varying mediump float q;
const int u = (ivec2(4, true)).ts.y * o;
const int s = (int(4.0) + -7 * 1) + ((4));
const int ae = s;
void main()
{
	gl_FragColor = (((vec4(1.25, 0.25, 0.25, -1.0))));
	if (float(float(float(3.75) + q)) + 0.001 >= float(int(u) * ivec2(c, ae).s))
	{
	}
	gl_FragColor = (g * gl_FragColor) * f + e.qpst * (vec4(d, c, -1, b) * a);
}