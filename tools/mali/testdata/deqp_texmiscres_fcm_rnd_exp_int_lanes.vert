attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute vec4 a_d;
attribute vec4 a_e;
attribute float a_o;
attribute float a_p;
varying mediump float b;
varying mediump float c;
varying mediump vec4 d;
varying mediump vec4 e;
varying mediump float o;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	o = a_o;
	p = a_p;
}
