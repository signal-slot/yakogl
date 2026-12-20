attribute vec4 dEQP_Position;
attribute float a_k;
attribute float a_a;
attribute float a_b;
attribute float a_c;
attribute float a_e;
attribute vec4 a_f;
varying mediump float k;
varying mediump float a;
varying mediump float b;
varying mediump float c;
varying mediump float e;
varying mediump vec4 f;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	a = a_a;
	b = a_b;
	c = a_c;
	e = a_e;
	f = a_f;
}
