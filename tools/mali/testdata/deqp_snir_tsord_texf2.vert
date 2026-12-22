attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_l;
attribute float a_m;
attribute vec2 a_n;
varying mediump vec3 b;
varying mediump float l;
varying mediump float m;
varying mediump vec2 n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	l = a_l;
	m = a_m;
	n = a_n;
}
