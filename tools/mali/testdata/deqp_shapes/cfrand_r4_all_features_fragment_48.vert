attribute vec4 dEQP_Position;
attribute float a_q;
attribute float a_i;
attribute vec2 a_g;
attribute float a_f;
varying mediump float q;
varying mediump float i;
varying mediump vec2 g;
varying mediump float f;

void main()
{
	gl_Position = dEQP_Position;
	q = a_q;
	i = a_i;
	g = a_g;
	f = a_f;
}
