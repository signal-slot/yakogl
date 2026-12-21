attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec2 a_e;
attribute float a_i;
attribute float a_t;
attribute float a_s;
attribute float a_r;
attribute vec3 a_o;
varying mediump float b;
varying mediump vec2 e;
varying mediump float i;
varying mediump float t;
varying mediump float s;
varying mediump float r;
varying mediump vec3 o;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	e = a_e;
	i = a_i;
	t = a_t;
	s = a_s;
	r = a_r;
	o = a_o;
}
