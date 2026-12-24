attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec2 a_n;
attribute vec2 a_m;
attribute vec4 a_l;
attribute vec4 a_q;
attribute float a_aa;
attribute float a_z;
varying mediump float d;
varying mediump vec2 n;
varying mediump vec2 m;
varying mediump vec4 l;
varying mediump vec4 q;
varying mediump float aa;
varying mediump float z;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	n = a_n;
	m = a_m;
	l = a_l;
	q = a_q;
	aa = a_aa;
	z = a_z;
}
