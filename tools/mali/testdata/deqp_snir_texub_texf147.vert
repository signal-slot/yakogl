attribute vec4 dEQP_Position;
attribute vec4 a_j;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
}
