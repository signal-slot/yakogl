attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec4 a_d;
attribute vec4 a_f;
attribute float a_g;
attribute float a_h;
attribute float a_l;
attribute float a_m;
varying mediump float b;
varying mediump vec4 d;
varying mediump vec4 f;
varying mediump float g;
varying mediump float h;
varying mediump float l;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	f = a_f;
	g = a_g;
	h = a_h;
	l = a_l;
	m = a_m;
}
