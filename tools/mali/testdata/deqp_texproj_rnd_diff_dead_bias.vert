attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute float a_d;
attribute float a_h;
attribute vec4 a_i;
attribute vec4 a_j;
attribute vec2 a_n;
varying mediump vec3 b;
varying mediump float d;
varying mediump float h;
varying mediump vec4 i;
varying mediump vec4 j;
varying mediump vec2 n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	h = a_h;
	i = a_i;
	j = a_j;
	n = a_n;
}
