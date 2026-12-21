attribute vec4 dEQP_Position;
attribute float a_g;
attribute float a_l;
attribute float a_b;
attribute float a_n;
attribute float a_o;
attribute float a_p;
attribute float a_r;
varying mediump float g;
varying mediump float l;
varying mediump float b;
varying mediump float n;
varying mediump float o;
varying mediump float p;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	l = a_l;
	b = a_b;
	n = a_n;
	o = a_o;
	p = a_p;
	r = a_r;
}
