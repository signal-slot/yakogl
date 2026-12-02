attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_i;
attribute float a_j;
attribute float a_l;
attribute float a_n;
attribute float a_q;
attribute float a_r;
varying mediump float b;
varying mediump float i;
varying mediump float j;
varying mediump float l;
varying mediump float n;
varying mediump float q;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	i = a_i;
	j = a_j;
	l = a_l;
	n = a_n;
	q = a_q;
	r = a_r;
}
