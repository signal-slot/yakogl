attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_d;
attribute float a_e;
attribute float a_f;
attribute float a_j;
attribute float a_k;
attribute float a_p;
varying mediump vec4 a;
varying mediump float d;
varying mediump float e;
varying mediump float f;
varying mediump float j;
varying mediump float k;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	e = a_e;
	f = a_f;
	j = a_j;
	k = a_k;
	p = a_p;
}
