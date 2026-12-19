attribute vec4 dEQP_Position;
attribute float a_o;
attribute float a_n;
attribute float a_b;
varying mediump float o;
varying mediump float n;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	o = a_o;
	n = a_n;
	b = a_b;
}
