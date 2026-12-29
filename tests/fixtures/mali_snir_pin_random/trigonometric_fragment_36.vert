attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_g;
attribute float a_i;
attribute float a_o;
attribute vec4 a_q;
varying mediump float e;
varying mediump float g;
varying mediump float i;
varying mediump float o;
varying mediump vec4 q;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	g = a_g;
	i = a_i;
	o = a_o;
	q = a_q;
}
