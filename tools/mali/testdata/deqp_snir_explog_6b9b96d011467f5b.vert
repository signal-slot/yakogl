attribute vec4 dEQP_Position;
attribute float a_f;
attribute float a_d;
attribute float a_b;
varying mediump float f;
varying mediump float d;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	d = a_d;
	b = a_b;
}
