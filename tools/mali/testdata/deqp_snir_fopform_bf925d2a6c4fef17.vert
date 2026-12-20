attribute vec4 dEQP_Position;
attribute float a_p;
attribute float a_a;
attribute float a_b;
attribute float a_e;
attribute float a_k;
attribute vec4 a_l;
attribute vec4 a_m;
varying mediump float p;
varying mediump float a;
varying mediump float b;
varying mediump float e;
varying mediump float k;
varying mediump vec4 l;
varying mediump vec4 m;

void main()
{
	gl_Position = dEQP_Position;
	p = a_p;
	a = a_a;
	b = a_b;
	e = a_e;
	k = a_k;
	l = a_l;
	m = a_m;
}
