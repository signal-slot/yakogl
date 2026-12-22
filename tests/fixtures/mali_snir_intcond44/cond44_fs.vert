attribute vec4 dEQP_Position;
attribute float a_j;
attribute vec2 a_h;
attribute float a_f;
attribute float a_b;
attribute vec3 a_c;
varying mediump float j;
varying mediump vec2 h;
varying mediump float f;
varying mediump float b;
varying mediump vec3 c;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	h = a_h;
	f = a_f;
	b = a_b;
	c = a_c;
}
