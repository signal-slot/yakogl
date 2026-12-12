attribute vec4 dEQP_Position;
attribute float a_p;
attribute vec4 a_b;
attribute vec2 a_h;
attribute vec2 a_k;
attribute vec4 a_j;
varying mediump float p;
varying mediump vec4 b;
varying mediump vec2 h;
varying mediump vec2 k;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	p = a_p;
	b = a_b;
	h = a_h;
	k = a_k;
	j = a_j;
}
