attribute vec4 dEQP_Position;
attribute vec2 a_e;
attribute float a_d;
varying mediump vec2 e;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	d = a_d;
}
