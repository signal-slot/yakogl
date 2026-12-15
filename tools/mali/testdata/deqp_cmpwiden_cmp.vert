attribute vec4 dEQP_Position;
attribute float a_j;
attribute vec4 a_i;
varying mediump float j;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	i = a_i;
}
