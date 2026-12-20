attribute vec4 dEQP_Position;
attribute float a_u;
attribute float a_b;
attribute float a_m;
varying mediump float u;
varying mediump float b;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	u = a_u;
	b = a_b;
	m = a_m;
}
