attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute vec4 a_c;
attribute float a_i;
attribute float a_q;
attribute vec2 a_ag;
attribute vec2 a_ah;
varying mediump vec4 a;
varying mediump float b;
varying mediump vec4 c;
varying mediump float i;
varying mediump float q;
varying mediump vec2 ag;
varying mediump vec2 ah;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	c = a_c;
	i = a_i;
	q = a_q;
	ag = a_ag;
	ah = a_ah;
}
