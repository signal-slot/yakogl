attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute float a_d;
attribute float a_e;
attribute float a_g;
varying mediump vec4 c;
varying mediump float d;
varying mediump float e;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	e = a_e;
	g = a_g;
}
