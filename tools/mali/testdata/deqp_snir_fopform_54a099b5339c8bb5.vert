attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute vec4 a_d;
attribute float a_e;
attribute float a_h;
attribute float a_i;
attribute float a_j;
varying mediump vec4 a;
varying mediump vec4 d;
varying mediump float e;
varying mediump float h;
varying mediump float i;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	e = a_e;
	h = a_h;
	i = a_i;
	j = a_j;
}
