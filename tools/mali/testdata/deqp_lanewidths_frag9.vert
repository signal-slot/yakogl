/* dEQP-GLES2.functional.shaders.random.all_features.fragment.9, VK-GL-CTS
 * 93bca018 (Apache-2.0), verbatim from the host dEQP-GLES2 program corpus
 * (tools/cts/deqp-es2-programs.sh, program f995428d1ddfacf5). */
attribute vec4 dEQP_Position;
attribute vec4 a_g;
attribute float a_l;
attribute vec4 a_m;
attribute float a_q;
attribute vec3 a_ac;
attribute vec3 a_z;
attribute float a_v;
varying mediump vec4 g;
varying mediump float l;
varying mediump vec4 m;
varying mediump float q;
varying mediump vec3 ac;
varying mediump vec3 z;
varying mediump float v;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	l = a_l;
	m = a_m;
	q = a_q;
	ac = a_ac;
	z = a_z;
	v = a_v;
}
