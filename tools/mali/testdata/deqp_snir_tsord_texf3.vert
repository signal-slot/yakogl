attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute float a_d;
attribute vec4 a_i;
attribute vec4 a_j;
varying mediump vec2 b;
varying mediump float d;
varying mediump vec4 i;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	i = a_i;
	j = a_j;
}
