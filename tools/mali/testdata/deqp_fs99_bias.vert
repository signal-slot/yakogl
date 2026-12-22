attribute vec4 dEQP_Position;
attribute float a_g;
attribute float a_f;
attribute vec3 a_c;
attribute float a_b;
varying mediump float g;
varying mediump float f;
varying mediump vec3 c;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	f = a_f;
	c = a_c;
	b = a_b;
}
