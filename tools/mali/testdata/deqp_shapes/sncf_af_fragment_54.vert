attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_c;
attribute vec3 a_d;
attribute vec4 a_e;
attribute vec2 a_o;
attribute float a_l;
attribute vec4 a_t;
varying mediump float b;
varying mediump vec3 c;
varying mediump vec3 d;
varying mediump vec4 e;
varying mediump vec2 o;
varying mediump float l;
varying mediump vec4 t;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	e = a_e;
	o = a_o;
	l = a_l;
	t = a_t;
}
