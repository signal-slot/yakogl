attribute vec4 dEQP_Position;
attribute float a_i;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
}
