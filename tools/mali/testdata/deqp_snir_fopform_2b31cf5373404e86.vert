attribute vec4 dEQP_Position;
attribute float a_m;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
}
