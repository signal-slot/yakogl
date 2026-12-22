attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec3 a_d;
attribute float a_g;
attribute float a_i;
attribute float a_m;
varying mediump float c;
varying mediump vec3 d;
varying mediump float g;
varying mediump float i;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	i = a_i;
	m = a_m;
}
