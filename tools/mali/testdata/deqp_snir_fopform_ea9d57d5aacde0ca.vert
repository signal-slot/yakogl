attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute vec4 a_c;
attribute float a_d;
attribute vec4 a_f;
attribute float a_g;
attribute float a_i;
varying mediump vec4 b;
varying mediump vec4 c;
varying mediump float d;
varying mediump vec4 f;
varying mediump float g;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	f = a_f;
	g = a_g;
	i = a_i;
}
