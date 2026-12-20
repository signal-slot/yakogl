attribute vec4 dEQP_Position;
attribute vec4 a_m;
attribute float a_a;
attribute float a_b;
varying mediump vec4 m;
varying mediump float a;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
	a = a_a;
	b = a_b;
}
