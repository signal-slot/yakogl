attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute vec4 a_k;
varying mediump vec4 c;
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	k = a_k;
}
