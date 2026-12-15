attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec4 a_g;
varying mediump float b;
varying mediump vec4 g;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	g = a_g;
}
