attribute vec4 dEQP_Position;
attribute vec2 a_k;
attribute float a_l;
attribute float a_n;
varying mediump vec2 k;
varying mediump float l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	l = a_l;
	n = a_n;
}
