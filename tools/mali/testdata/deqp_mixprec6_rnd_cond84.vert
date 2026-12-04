attribute vec4 dEQP_Position;
attribute float a_v;
attribute float a_s;
attribute float a_e;
attribute float a_b;
attribute float a_n;
varying mediump float v;
varying mediump float s;
varying mediump float e;
varying mediump float b;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	v = a_v;
	s = a_s;
	e = a_e;
	b = a_b;
	n = a_n;
}
