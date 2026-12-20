attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_r;
attribute float a_f;
attribute float a_e;
attribute vec4 a_d;
attribute vec4 a_c;
varying mediump vec3 b;
varying mediump float r;
varying mediump float f;
varying mediump float e;
varying mediump vec4 d;
varying mediump vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	r = a_r;
	f = a_f;
	e = a_e;
	d = a_d;
	c = a_c;
}
