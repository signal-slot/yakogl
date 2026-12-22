attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_c;
attribute float a_j;
attribute vec2 a_n;
varying mediump float b;
varying mediump vec3 c;
varying mediump float j;
varying mediump vec2 n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	j = a_j;
	n = a_n;
}
