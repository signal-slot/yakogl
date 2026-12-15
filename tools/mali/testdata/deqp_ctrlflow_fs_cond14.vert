attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute vec3 a_d;
attribute float a_g;
varying mediump vec4 b;
varying mediump vec3 d;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	g = a_g;
}
