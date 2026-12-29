attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute float a_f;
attribute vec2 a_j;
attribute vec2 a_k;
attribute float a_m;
attribute float a_n;
varying mediump float b;
varying mediump float c;
varying mediump float f;
varying mediump vec2 j;
varying mediump vec2 k;
varying mediump float m;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	f = a_f;
	j = a_j;
	k = a_k;
	m = a_m;
	n = a_n;
}
