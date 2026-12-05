attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute float a_g;
attribute float a_h;
attribute float a_j;
attribute float a_l;
attribute float a_n;
varying mediump vec4 a;
varying mediump float b;
varying mediump float g;
varying mediump float h;
varying mediump float j;
varying mediump float l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	g = a_g;
	h = a_h;
	j = a_j;
	l = a_l;
	n = a_n;
}
