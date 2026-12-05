attribute vec4 dEQP_Position;
attribute vec4 a_g;
attribute float a_e;
varying mediump vec4 g;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	e = a_e;
}
