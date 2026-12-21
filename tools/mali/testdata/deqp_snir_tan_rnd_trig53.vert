attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_c;
attribute vec3 a_d;
attribute float a_e;
varying mediump vec4 a;
varying mediump float c;
varying mediump vec3 d;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	c = a_c;
	d = a_d;
	e = a_e;
}
