attribute vec4 dEQP_Position;
attribute vec2 a_d;
attribute vec4 a_g;
attribute float a_j;
varying mediump vec2 d;
varying mediump vec4 g;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	g = a_g;
	j = a_j;
}
