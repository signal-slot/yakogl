attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_l;
attribute vec4 a_m;
attribute vec4 a_n;
attribute float a_q;
attribute vec4 a_s;
attribute vec2 a_t;
varying mediump float a;
varying mediump vec4 l;
varying mediump vec4 m;
varying mediump vec4 n;
varying mediump float q;
varying mediump vec4 s;
varying mediump vec2 t;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	l = a_l;
	m = a_m;
	n = a_n;
	q = a_q;
	s = a_s;
	t = a_t;
}
