attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_c;
attribute vec4 a_d;
attribute float a_e;
attribute float a_f;
attribute float a_h;
varying mediump float a;
varying mediump float b;
varying mediump float c;
varying mediump vec4 d;
varying mediump float e;
varying mediump float f;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	f = a_f;
	h = a_h;
}
