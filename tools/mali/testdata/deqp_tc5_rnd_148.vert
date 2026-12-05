attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute float a_d;
attribute float a_f;
attribute vec4 a_k;
attribute float a_m;
varying mediump vec2 b;
varying mediump float d;
varying mediump float f;
varying mediump vec4 k;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	f = a_f;
	k = a_k;
	m = a_m;
}
