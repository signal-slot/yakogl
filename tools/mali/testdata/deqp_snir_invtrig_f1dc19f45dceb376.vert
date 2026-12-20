attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_e;
varying mediump float d;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	e = a_e;
}
