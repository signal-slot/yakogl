attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_d;
varying mediump float a;
varying mediump vec4 d;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
}
