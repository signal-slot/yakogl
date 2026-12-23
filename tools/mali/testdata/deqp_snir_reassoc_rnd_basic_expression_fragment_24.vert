attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute float a_m;
attribute float a_s;
varying mediump float b;
varying mediump float c;
varying mediump float m;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	m = a_m;
	s = a_s;
}
