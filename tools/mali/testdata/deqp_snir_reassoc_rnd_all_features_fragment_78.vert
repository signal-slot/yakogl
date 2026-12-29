attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute vec4 a_s;
attribute float a_o;
attribute float a_m;
attribute vec3 a_g;
attribute vec4 a_d;
varying mediump vec4 a;
varying mediump float b;
varying mediump vec4 s;
varying mediump float o;
varying mediump float m;
varying mediump vec3 g;
varying mediump vec4 d;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	s = a_s;
	o = a_o;
	m = a_m;
	g = a_g;
	d = a_d;
}
