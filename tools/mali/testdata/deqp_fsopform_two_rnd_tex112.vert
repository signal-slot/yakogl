attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_k;
attribute vec4 a_l;
attribute vec2 a_n;
varying mediump float c;
varying mediump float k;
varying mediump vec4 l;
varying mediump vec2 n;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	k = a_k;
	l = a_l;
	n = a_n;
}
