attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute vec3 a_c;
attribute float a_f;
attribute float a_g;
attribute float a_i;
attribute vec2 a_n;
attribute float a_p;
varying mediump vec2 b;
varying mediump vec3 c;
varying mediump float f;
varying mediump float g;
varying mediump float i;
varying mediump vec2 n;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	f = a_f;
	g = a_g;
	i = a_i;
	n = a_n;
	p = a_p;
}
