attribute vec4 dEQP_Position;
attribute vec2 a_g;
attribute vec2 a_f;
attribute float a_d;
attribute float a_c;
varying mediump vec2 g;
varying mediump vec2 f;
varying mediump float d;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	f = a_f;
	d = a_d;
	c = a_c;
}
