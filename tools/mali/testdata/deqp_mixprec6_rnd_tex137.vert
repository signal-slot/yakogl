attribute vec4 dEQP_Position;
attribute vec4 a_o;
attribute vec2 a_f;
attribute float a_g;
attribute float a_h;
attribute float a_i;
attribute float a_j;
attribute float a_m;
varying mediump vec4 o;
varying mediump vec2 f;
varying mediump float g;
varying mediump float h;
varying mediump float i;
varying mediump float j;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	o = a_o;
	f = a_f;
	g = a_g;
	h = a_h;
	i = a_i;
	j = a_j;
	m = a_m;
}
