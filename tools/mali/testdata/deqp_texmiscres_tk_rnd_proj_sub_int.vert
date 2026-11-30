attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_g;
attribute float a_l;
attribute float a_q;
attribute float a_s;
varying mediump float c;
varying mediump float d;
varying mediump float g;
varying mediump float l;
varying mediump float q;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	l = a_l;
	q = a_q;
	s = a_s;
}
