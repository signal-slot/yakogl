attribute vec4 dEQP_Position;
attribute vec4 a_d;
attribute float a_f;
attribute float a_g;
attribute vec4 a_i;
attribute float a_m;
varying mediump vec4 d;
varying mediump float f;
varying mediump float g;
varying mediump vec4 i;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
	g = a_g;
	i = a_i;
	m = a_m;
}
