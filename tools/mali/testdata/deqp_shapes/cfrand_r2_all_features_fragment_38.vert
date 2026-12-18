attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute float a_c;
attribute float a_f;
attribute vec3 a_m;
attribute float a_p;
attribute float a_u;
varying mediump vec4 a;
varying mediump float b;
varying mediump float c;
varying mediump float f;
varying mediump vec3 m;
varying mediump float p;
varying mediump float u;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	c = a_c;
	f = a_f;
	m = a_m;
	p = a_p;
	u = a_u;
}
