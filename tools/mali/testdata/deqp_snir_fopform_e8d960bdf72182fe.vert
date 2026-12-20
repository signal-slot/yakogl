attribute vec4 dEQP_Position;
attribute float a_i;
attribute float a_b;
varying mediump float i;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	b = a_b;
}
