attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec4 a_c;
attribute float a_f;
attribute float a_n;
varying mediump float b;
varying mediump vec4 c;
varying mediump float f;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	f = a_f;
	n = a_n;
}
