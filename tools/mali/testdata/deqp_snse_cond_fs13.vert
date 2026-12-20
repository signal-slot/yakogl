attribute vec4 dEQP_Position;
attribute float a_r;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	r = a_r;
}
