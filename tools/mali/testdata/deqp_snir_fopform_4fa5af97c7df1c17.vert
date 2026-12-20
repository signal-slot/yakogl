attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_e;
attribute float a_o;
varying mediump float c;
varying mediump float e;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
	o = a_o;
}
