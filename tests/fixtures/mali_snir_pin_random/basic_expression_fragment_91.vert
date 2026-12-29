attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute float a_c;
varying mediump vec4 b;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
}
