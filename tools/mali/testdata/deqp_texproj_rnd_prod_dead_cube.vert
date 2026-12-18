attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec2 a_d;
attribute vec4 a_e;
attribute float a_i;
attribute float a_m;
attribute float a_n;
varying mediump float c;
varying mediump vec2 d;
varying mediump vec4 e;
varying mediump float i;
varying mediump float m;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	e = a_e;
	i = a_i;
	m = a_m;
	n = a_n;
}
