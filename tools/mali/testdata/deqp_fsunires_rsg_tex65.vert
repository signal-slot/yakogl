attribute vec4 dEQP_Position;
attribute float a_e;
attribute vec4 a_p;
varying mediump float e;
varying mediump vec4 p;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	p = a_p;
}
