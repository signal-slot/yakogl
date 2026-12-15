attribute vec4 dEQP_Position;
attribute float a_h;
attribute float a_g;
attribute float a_d;
attribute float a_b;
attribute float a_a;
varying mediump float h;
varying mediump float g;
varying mediump float d;
varying mediump float b;
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	g = a_g;
	d = a_d;
	b = a_b;
	a = a_a;
}
