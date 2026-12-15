attribute vec4 dEQP_Position;
attribute float a_l;
attribute vec3 a_b;
attribute float a_c;
attribute float a_g;
attribute float a_i;
attribute float a_j;
varying mediump float l;
varying mediump vec3 b;
varying mediump float c;
varying mediump float g;
varying mediump float i;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	l = a_l;
	b = a_b;
	c = a_c;
	g = a_g;
	i = a_i;
	j = a_j;
}
