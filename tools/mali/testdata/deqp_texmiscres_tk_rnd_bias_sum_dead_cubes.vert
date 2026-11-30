attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec2 a_c;
attribute float a_g;
attribute float a_j;
attribute float a_m;
varying mediump float b;
varying mediump vec2 c;
varying mediump float g;
varying mediump float j;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	g = a_g;
	j = a_j;
	m = a_m;
}
