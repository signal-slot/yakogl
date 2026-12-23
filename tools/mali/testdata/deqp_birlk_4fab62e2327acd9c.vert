attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_c;
varying mediump float a;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	c = a_c;
}
