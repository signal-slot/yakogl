attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_g;
attribute float a_m;
varying mediump float e;
varying mediump float g;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	g = a_g;
	m = a_m;
}
