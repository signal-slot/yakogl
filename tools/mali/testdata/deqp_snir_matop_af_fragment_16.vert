attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_e;
attribute float a_f;
attribute float a_g;
attribute float a_h;
attribute float a_k;
attribute float a_l;
varying mediump float c;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump float h;
varying mediump float k;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
	f = a_f;
	g = a_g;
	h = a_h;
	k = a_k;
	l = a_l;
}
