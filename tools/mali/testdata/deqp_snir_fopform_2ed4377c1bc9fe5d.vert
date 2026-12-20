attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute float a_d;
attribute float a_e;
attribute float a_g;
attribute float a_j;
attribute float a_l;
varying mediump float b;
varying mediump float c;
varying mediump float d;
varying mediump float e;
varying mediump float g;
varying mediump float j;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	g = a_g;
	j = a_j;
	l = a_l;
}
