attribute vec4 dEQP_Position;
attribute float a_j;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
}
