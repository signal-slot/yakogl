// dEQP-GLES2.functional.shaders.random.scalar_conversion.combined.64
attribute vec4 dEQP_Position;
const float w = (float(-2.5) - -6.0);
const float v = float((4.5));
const int p = (int(-11)) - int(-7.0);
const int q = int(float(-3.5) - float(-7.5));
const int r = int(float(4.5) - -0.5);
const bool t = bool(float(-4.5) + float(5.5));
uniform mediump int u;
varying mediump vec3 c;
varying mediump float e;
varying mediump vec4 i;
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	c = vec3(16, v, q) * vec3(1.5, 0, 0.25) * vec3(float(0.5), int(0), t);
	e = float(-4.0) * float(t) - 2.5 * -1.0;
	k = vec4(8.25, -6.25, -5.0, q) - vec4(8, -2.0, e, -2) + vec4(-0.5, w, v, float(-8));
	int s = int(-2.0) + u;
	e = float(int(t) + s);
	vec4 o = vec4(r, q, float(8), p);
	i = o;
}
