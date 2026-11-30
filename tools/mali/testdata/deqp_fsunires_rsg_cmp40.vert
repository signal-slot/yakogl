attribute vec4 dEQP_Position;
attribute float a_m;
attribute vec4 a_b;
attribute float a_d;
attribute float a_i;
varying mediump float m;
varying mediump vec4 b;
varying mediump float d;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
	b = a_b;
	d = a_d;
	i = a_i;
}
