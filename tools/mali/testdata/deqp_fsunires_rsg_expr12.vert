attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute vec4 a_f;
attribute float a_h;
attribute float a_j;
attribute float a_k;
varying mediump float b;
varying mediump float c;
varying mediump vec4 f;
varying mediump float h;
varying mediump float j;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	f = a_f;
	h = a_h;
	j = a_j;
	k = a_k;
}
