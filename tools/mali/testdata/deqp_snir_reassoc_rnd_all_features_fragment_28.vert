attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_c;
attribute vec3 a_m;
attribute vec2 a_f;
varying mediump float a;
varying mediump float c;
varying mediump vec3 m;
varying mediump vec2 f;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	c = a_c;
	m = a_m;
	f = a_f;
}
