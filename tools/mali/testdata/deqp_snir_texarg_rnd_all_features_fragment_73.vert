attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute float a_d;
attribute vec4 a_e;
attribute vec4 a_g;
attribute float a_j;
varying mediump vec2 b;
varying mediump float d;
varying mediump vec4 e;
varying mediump vec4 g;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	e = a_e;
	g = a_g;
	j = a_j;
}
