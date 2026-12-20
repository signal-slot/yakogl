attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_c;
attribute vec3 a_d;
varying mediump float a;
varying mediump float b;
varying mediump float c;
varying mediump vec3 d;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	c = a_c;
	d = a_d;
}
