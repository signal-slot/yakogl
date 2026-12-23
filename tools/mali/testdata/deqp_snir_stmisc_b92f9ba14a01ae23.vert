attribute vec4 dEQP_Position;
attribute vec4 a_p;
attribute vec4 a_b;
attribute float a_c;
attribute float a_h;
attribute vec2 a_k;
varying mediump vec4 p;
varying mediump vec4 b;
varying mediump float c;
varying mediump float h;
varying mediump vec2 k;

void main()
{
	gl_Position = dEQP_Position;
	p = a_p;
	b = a_b;
	c = a_c;
	h = a_h;
	k = a_k;
}
