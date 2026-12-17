attribute vec4 dEQP_Position;
attribute float a_k;
attribute float a_h;
attribute float a_d;
attribute vec4 a_b;
attribute vec4 a_a;
attribute float a_l;
attribute float a_r;
varying mediump float k;
varying mediump float h;
varying mediump float d;
varying mediump vec4 b;
varying mediump vec4 a;
varying mediump float l;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	h = a_h;
	d = a_d;
	b = a_b;
	a = a_a;
	l = a_l;
	r = a_r;
}
