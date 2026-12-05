attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_d;
attribute float a_n;
attribute float a_o;
attribute float a_r;
attribute float a_s;
attribute float a_t;
varying mediump float a;
varying mediump float d;
varying mediump float n;
varying mediump float o;
varying mediump float r;
varying mediump float s;
varying mediump float t;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	n = a_n;
	o = a_o;
	r = a_r;
	s = a_s;
	t = a_t;
}
