attribute vec4 dEQP_Position;
attribute vec4 a_k;
attribute vec4 a_f;
attribute vec4 a_j;
varying mediump vec4 k;
varying mediump vec4 f;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	f = a_f;
	j = a_j;
}
