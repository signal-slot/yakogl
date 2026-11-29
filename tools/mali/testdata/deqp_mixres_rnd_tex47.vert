attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_d;
attribute float a_e;
attribute float a_j;
attribute float a_p;
varying mediump vec4 a;
varying mediump float d;
varying mediump float e;
varying mediump float j;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	e = a_e;
	j = a_j;
	p = a_p;
}
