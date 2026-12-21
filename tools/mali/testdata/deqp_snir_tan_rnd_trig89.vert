attribute vec4 dEQP_Position;
attribute float a_f;
attribute vec3 a_b;
attribute vec3 a_c;
varying mediump float f;
varying mediump vec3 b;
varying mediump vec3 c;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	b = a_b;
	c = a_c;
}
