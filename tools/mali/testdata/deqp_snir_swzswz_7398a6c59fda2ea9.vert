attribute vec4 dEQP_Position;
attribute vec4 a_p;
attribute float a_b;
attribute float a_e;
attribute float a_k;
varying mediump vec4 p;
varying mediump float b;
varying mediump float e;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	p = a_p;
	b = a_b;
	e = a_e;
	k = a_k;
}
