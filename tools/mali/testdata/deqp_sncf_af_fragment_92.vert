attribute vec4 dEQP_Position;
attribute vec4 a_j;
attribute float a_c;
attribute float a_b;
varying mediump vec4 j;
varying mediump float c;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	c = a_c;
	b = a_b;
}
