attribute vec4 dEQP_Position;
attribute vec4 a_f;
attribute vec2 a_i;
attribute vec2 a_j;
varying mediump vec4 f;
varying mediump vec2 i;
varying mediump vec2 j;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	i = a_i;
	j = a_j;
}
