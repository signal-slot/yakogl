attribute vec4 dEQP_Position;
attribute float a_af;
attribute float a_g;
attribute vec4 a_l;
attribute float a_q;
attribute vec2 a_z;
attribute float a_ac;
varying mediump float af;
varying mediump float g;
varying mediump vec4 l;
varying mediump float q;
varying mediump vec2 z;
varying mediump float ac;

void main()
{
	gl_Position = dEQP_Position;
	af = a_af;
	g = a_g;
	l = a_l;
	q = a_q;
	z = a_z;
	ac = a_ac;
}
