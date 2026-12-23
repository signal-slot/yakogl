attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_f;
attribute float a_h;
attribute float a_i;
attribute float a_l;
attribute vec4 a_o;
attribute float a_p;
varying mediump float b;
varying mediump float f;
varying mediump float h;
varying mediump float i;
varying mediump float l;
varying mediump vec4 o;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	f = a_f;
	h = a_h;
	i = a_i;
	l = a_l;
	o = a_o;
	p = a_p;
}
