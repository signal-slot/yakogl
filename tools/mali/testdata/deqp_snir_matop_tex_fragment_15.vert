attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_d;
attribute float a_e;
attribute float a_f;
attribute float a_g;
attribute float a_h;
attribute float a_i;
varying mediump float a;
varying mediump vec4 d;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump float h;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	e = a_e;
	f = a_f;
	g = a_g;
	h = a_h;
	i = a_i;
}
