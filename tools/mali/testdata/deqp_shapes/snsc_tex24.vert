attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_e;
attribute float a_f;
attribute float a_i;
attribute float a_j;
attribute float a_k;
attribute float a_n;
varying mediump float b;
varying mediump float e;
varying mediump float f;
varying mediump float i;
varying mediump float j;
varying mediump float k;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
	f = a_f;
	i = a_i;
	j = a_j;
	k = a_k;
	n = a_n;
}
