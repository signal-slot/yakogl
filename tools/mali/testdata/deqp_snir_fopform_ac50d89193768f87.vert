attribute vec4 dEQP_Position;
attribute float a_g;
attribute vec2 a_l;
varying mediump float g;
varying mediump vec2 l;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	l = a_l;
}
