attribute vec4 dEQP_Position;
attribute vec4 a_i;
attribute float a_f;
attribute vec4 a_a;
attribute vec4 a_b;
attribute vec4 a_c;
varying mediump vec4 i;
varying mediump float f;
varying mediump vec4 a;
varying mediump vec4 b;
varying mediump vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	f = a_f;
	a = a_a;
	b = a_b;
	c = a_c;
}
