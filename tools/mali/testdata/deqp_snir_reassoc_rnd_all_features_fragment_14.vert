attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_c;
attribute vec4 a_d;
attribute float a_h;
attribute float a_i;
varying mediump float b;
varying mediump vec3 c;
varying mediump vec4 d;
varying mediump float h;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	h = a_h;
	i = a_i;
}
