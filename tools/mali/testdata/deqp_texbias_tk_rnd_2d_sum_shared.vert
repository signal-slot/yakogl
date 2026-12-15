attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec2 a_d;
attribute float a_h;
varying mediump float b;
varying mediump vec2 d;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	h = a_h;
}
