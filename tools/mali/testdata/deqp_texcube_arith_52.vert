attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_f;
varying mediump float b;
varying mediump vec3 f;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	f = a_f;
}
