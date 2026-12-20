attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec2 a_e;
varying mediump float c;
varying mediump vec2 e;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
}
