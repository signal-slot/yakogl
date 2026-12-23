attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_c;
attribute float a_i;
attribute vec2 a_f;
attribute vec4 a_j;
varying mediump float a;
varying mediump float c;
varying mediump float i;
varying mediump vec2 f;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	c = a_c;
	i = a_i;
	f = a_f;
	j = a_j;
}
