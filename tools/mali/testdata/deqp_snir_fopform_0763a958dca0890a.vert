attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_d;
attribute float a_f;
attribute float a_g;
attribute float a_h;
varying mediump float b;
varying mediump float d;
varying mediump float f;
varying mediump float g;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	f = a_f;
	g = a_g;
	h = a_h;
}
