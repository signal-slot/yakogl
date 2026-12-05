attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_e;
attribute vec4 a_f;
attribute vec4 a_g;
varying mediump float a;
varying mediump vec4 e;
varying mediump vec4 f;
varying mediump vec4 g;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	e = a_e;
	f = a_f;
	g = a_g;
}
