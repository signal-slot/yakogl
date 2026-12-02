attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_e;
attribute float a_i;
attribute float a_j;
attribute float a_n;
attribute vec4 a_o;
varying mediump vec4 a;
varying mediump float e;
varying mediump float i;
varying mediump float j;
varying mediump float n;
varying mediump vec4 o;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	e = a_e;
	i = a_i;
	j = a_j;
	n = a_n;
	o = a_o;
}
