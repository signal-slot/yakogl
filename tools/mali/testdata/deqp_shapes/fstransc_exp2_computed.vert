attribute vec4 dEQP_Position;
attribute vec4 a_b;
varying mediump vec4 b;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
}
