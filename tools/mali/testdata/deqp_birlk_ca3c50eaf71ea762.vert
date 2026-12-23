attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute vec4 a_f;
attribute vec4 a_j;
varying mediump vec4 a;
varying mediump vec4 f;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	f = a_f;
	j = a_j;
}
