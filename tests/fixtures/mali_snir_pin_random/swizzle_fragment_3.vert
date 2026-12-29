attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_b;
attribute vec4 a_e;
attribute vec3 a_i;
varying mediump vec4 a;
varying mediump float b;
varying mediump vec4 e;
varying mediump vec3 i;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	e = a_e;
	i = a_i;
}
