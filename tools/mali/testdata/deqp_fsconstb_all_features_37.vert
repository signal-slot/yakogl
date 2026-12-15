attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec3 a_h;
attribute vec4 a_l;
attribute float a_o;
attribute float a_t;
attribute vec3 a_w;
varying mediump float a;
varying mediump vec3 h;
varying mediump vec4 l;
varying mediump float o;
varying mediump float t;
varying mediump vec3 w;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	h = a_h;
	l = a_l;
	o = a_o;
	t = a_t;
	w = a_w;
}
