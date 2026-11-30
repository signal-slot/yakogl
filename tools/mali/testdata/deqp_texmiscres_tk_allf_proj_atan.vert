attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_f;
varying mediump vec3 b;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	f = a_f;
}
