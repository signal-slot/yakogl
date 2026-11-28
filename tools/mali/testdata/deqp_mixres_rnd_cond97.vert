attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec4 a_g;
attribute float a_f;
attribute float a_e;
attribute vec4 a_m;
attribute float a_s;
varying mediump float b;
varying mediump vec4 g;
varying mediump float f;
varying mediump float e;
varying mediump vec4 m;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	g = a_g;
	f = a_f;
	e = a_e;
	m = a_m;
	s = a_s;
}
