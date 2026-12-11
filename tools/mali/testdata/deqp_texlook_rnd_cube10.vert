attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_h;
varying mediump vec3 b;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	h = a_h;
}
