attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute float a_d;
attribute vec4 a_f;
attribute float a_h;
attribute float a_o;
attribute float a_p;
varying mediump float b;
varying mediump float c;
varying mediump float d;
varying mediump vec4 f;
varying mediump float h;
varying mediump float o;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	f = a_f;
	h = a_h;
	o = a_o;
	p = a_p;
}
