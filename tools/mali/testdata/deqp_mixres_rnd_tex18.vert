attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_g;
attribute float a_l;
attribute float a_r;
varying mediump vec3 b;
varying mediump float g;
varying mediump float l;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	g = a_g;
	l = a_l;
	r = a_r;
}
