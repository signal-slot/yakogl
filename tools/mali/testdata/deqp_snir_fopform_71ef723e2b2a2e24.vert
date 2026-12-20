attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute vec4 a_b;
attribute vec4 a_c;
attribute float a_f;
attribute vec4 a_h;
attribute float a_k;
varying mediump vec4 a;
varying mediump vec4 b;
varying mediump vec4 c;
varying mediump float f;
varying mediump vec4 h;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	c = a_c;
	f = a_f;
	h = a_h;
	k = a_k;
}
