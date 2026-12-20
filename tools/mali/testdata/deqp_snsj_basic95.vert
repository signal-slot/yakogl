attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute float a_c;
attribute float a_d;
attribute float a_e;
attribute float a_f;
attribute float a_g;
attribute vec4 a_h;
varying mediump vec4 b;
varying mediump float c;
varying mediump float d;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump vec4 h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	f = a_f;
	g = a_g;
	h = a_h;
}
