attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec4 a_e;
varying mediump float d;
varying mediump vec4 e;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	e = a_e;
}
