attribute vec4 dEQP_Position;
attribute vec4 a_n;
attribute float a_l;
attribute float a_b;
attribute float a_g;
varying mediump vec4 n;
varying mediump float l;
varying mediump float b;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
	l = a_l;
	b = a_b;
	g = a_g;
}
