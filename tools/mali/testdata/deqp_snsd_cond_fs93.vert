attribute vec4 dEQP_Position;
attribute float a_q;
attribute float a_d;
varying mediump float q;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	q = a_q;
	d = a_d;
}
