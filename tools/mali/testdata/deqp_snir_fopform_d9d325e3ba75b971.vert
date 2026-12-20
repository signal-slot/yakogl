attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_d;
attribute float a_e;
attribute float a_h;
varying mediump float b;
varying mediump vec3 d;
varying mediump float e;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	e = a_e;
	h = a_h;
}
