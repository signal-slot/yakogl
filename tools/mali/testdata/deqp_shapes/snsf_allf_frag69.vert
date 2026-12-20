attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_g;
attribute float a_h;
attribute float a_i;
attribute float a_u;
attribute float a_w;
attribute vec2 a_x;
varying mediump float b;
varying mediump vec3 g;
varying mediump float h;
varying mediump float i;
varying mediump float u;
varying mediump float w;
varying mediump vec2 x;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	g = a_g;
	h = a_h;
	i = a_i;
	u = a_u;
	w = a_w;
	x = a_x;
}
