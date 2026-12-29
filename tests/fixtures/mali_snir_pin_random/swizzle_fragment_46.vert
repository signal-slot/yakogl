attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_d;
attribute float a_i;
attribute vec4 a_l;
varying mediump float a;
varying mediump float b;
varying mediump float d;
varying mediump float i;
varying mediump vec4 l;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	d = a_d;
	i = a_i;
	l = a_l;
}
