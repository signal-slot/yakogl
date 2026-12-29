attribute vec4 dEQP_Position;
attribute vec4 a_g;
attribute float a_h;
attribute vec3 a_i;
attribute float a_n;
attribute float a_q;
attribute vec2 a_u;
varying mediump vec4 g;
varying mediump float h;
varying mediump vec3 i;
varying mediump float n;
varying mediump float q;
varying mediump vec2 u;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	h = a_h;
	i = a_i;
	n = a_n;
	q = a_q;
	u = a_u;
}
