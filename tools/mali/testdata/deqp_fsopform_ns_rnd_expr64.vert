attribute vec4 dEQP_Position;
attribute vec4 a_n;
attribute float a_m;
varying mediump vec4 n;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
	m = a_m;
}
