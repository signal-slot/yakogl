attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_e;
attribute float a_l;
varying mediump float c;
varying mediump float e;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
	l = a_l;
}
