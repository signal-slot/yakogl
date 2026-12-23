attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_x;
attribute float a_w;
attribute float a_t;
attribute vec4 a_s;
attribute vec4 a_p;
attribute vec3 a_l;
varying mediump float b;
varying mediump float x;
varying mediump float w;
varying mediump float t;
varying mediump vec4 s;
varying mediump vec4 p;
varying mediump vec3 l;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	x = a_x;
	w = a_w;
	t = a_t;
	s = a_s;
	p = a_p;
	l = a_l;
}
