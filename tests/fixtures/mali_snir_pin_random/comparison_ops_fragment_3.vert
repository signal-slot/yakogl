attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute vec4 a_h;
attribute float a_l;
attribute vec4 a_n;
varying mediump vec4 a;
varying mediump float b;
varying mediump vec4 h;
varying mediump float l;
varying mediump vec4 n;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	h = a_h;
	l = a_l;
	n = a_n;
}
