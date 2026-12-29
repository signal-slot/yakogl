attribute vec4 dEQP_Position;
attribute float a_t;
attribute float a_a;
attribute float a_e;
attribute float a_f;
attribute float a_h;
attribute float a_l;
varying mediump float t;
varying mediump float a;
varying mediump float e;
varying mediump float f;
varying mediump float h;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	t = a_t;
	a = a_a;
	e = a_e;
	f = a_f;
	h = a_h;
	l = a_l;
}
