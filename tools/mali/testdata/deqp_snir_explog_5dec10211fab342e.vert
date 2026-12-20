attribute vec4 dEQP_Position;
attribute float a_h;
attribute vec4 a_a;
attribute vec2 a_l;
varying mediump float h;
varying mediump vec4 a;
varying mediump vec2 l;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	a = a_a;
	l = a_l;
}
