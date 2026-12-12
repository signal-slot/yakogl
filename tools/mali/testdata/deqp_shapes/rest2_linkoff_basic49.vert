attribute vec4 dEQP_Position;
attribute float a_g;
attribute vec4 a_b;
attribute vec4 a_c;
attribute float a_d;
attribute float a_e;
attribute float a_f;
varying mediump float g;
varying mediump vec4 b;
varying mediump vec4 c;
varying mediump float d;
varying mediump float e;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	f = a_f;
}
