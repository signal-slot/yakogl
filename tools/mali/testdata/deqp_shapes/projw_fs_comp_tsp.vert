attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute vec2 a_n;
attribute float a_j;
attribute float a_i;
attribute float a_g;
attribute float a_d;
attribute vec4 a_c;
varying mediump vec3 b;
varying mediump vec2 n;
varying mediump float j;
varying mediump float i;
varying mediump float g;
varying mediump float d;
varying mediump vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	n = a_n;
	j = a_j;
	i = a_i;
	g = a_g;
	d = a_d;
	c = a_c;
}
