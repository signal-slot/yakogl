attribute vec4 dEQP_Position;
attribute vec2 a_l;
attribute float a_b;
attribute float a_d;
attribute vec3 a_g;
varying mediump vec2 l;
varying mediump float b;
varying mediump float d;
varying mediump vec3 g;

void main()
{
	gl_Position = dEQP_Position;
	l = a_l;
	b = a_b;
	d = a_d;
	g = a_g;
}
