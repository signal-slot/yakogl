attribute vec4 dEQP_Position;
attribute float a_k;
attribute vec4 a_l;
attribute vec4 a_n;
varying mediump float k;
varying mediump vec4 l;
varying mediump vec4 n;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	l = a_l;
	n = a_n;
}
