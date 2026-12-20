attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_e;
attribute float a_n;
attribute float a_o;
varying mediump float b;
varying mediump float e;
varying mediump float n;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
	n = a_n;
	o = a_o;
}
