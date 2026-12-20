attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_b;
attribute float a_d;
varying mediump float a;
varying mediump float b;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	b = a_b;
	d = a_d;
}
