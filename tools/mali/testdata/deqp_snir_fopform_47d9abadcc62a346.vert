attribute vec4 dEQP_Position;
attribute float a_e;
attribute vec4 a_i;
attribute float a_j;
attribute float a_l;
attribute float a_n;
varying mediump float e;
varying mediump vec4 i;
varying mediump float j;
varying mediump float l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	i = a_i;
	j = a_j;
	l = a_l;
	n = a_n;
}
