attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_e;
attribute vec4 a_h;
attribute float a_k;
attribute float a_p;
varying mediump float a;
varying mediump float b;
varying mediump float e;
varying mediump vec4 h;
varying mediump float k;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	e = a_e;
	h = a_h;
	k = a_k;
	p = a_p;
}
