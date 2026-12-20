attribute vec4 dEQP_Position;
attribute float a_m;
attribute vec4 a_b;
attribute vec3 a_c;
attribute vec3 a_d;
attribute float a_f;
attribute float a_j;
varying mediump float m;
varying mediump vec4 b;
varying mediump vec3 c;
varying mediump vec3 d;
varying mediump float f;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
	b = a_b;
	c = a_c;
	d = a_d;
	f = a_f;
	j = a_j;
}
