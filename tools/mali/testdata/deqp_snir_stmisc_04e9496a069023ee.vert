attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_l;
attribute float a_n;
varying mediump vec4 a;
varying mediump float l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	l = a_l;
	n = a_n;
}
