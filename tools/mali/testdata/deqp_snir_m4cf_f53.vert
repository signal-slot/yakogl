attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute float a_d;
attribute float a_x;
attribute float a_v;
attribute float a_t;
attribute float a_r;
attribute float a_p;
varying mediump vec2 b;
varying mediump float d;
varying mediump float x;
varying mediump float v;
varying mediump float t;
varying mediump float r;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	x = a_x;
	v = a_v;
	t = a_t;
	r = a_r;
	p = a_p;
}
