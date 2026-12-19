attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute float a_a;
varying mediump vec4 c;
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	a = a_a;
}
