attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_d;
attribute vec2 a_g;
attribute float a_h;
varying mediump float b;
varying mediump float d;
varying mediump vec2 g;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	g = a_g;
	h = a_h;
}
