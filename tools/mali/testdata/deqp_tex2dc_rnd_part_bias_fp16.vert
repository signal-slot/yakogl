attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec3 a_d;
attribute vec4 a_e;
attribute vec4 a_g;
attribute float a_i;
attribute float a_l;
varying mediump float c;
varying mediump vec3 d;
varying mediump vec4 e;
varying mediump vec4 g;
varying mediump float i;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	e = a_e;
	g = a_g;
	i = a_i;
	l = a_l;
}
