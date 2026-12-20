attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec4 a_f;
varying mediump float d;
varying mediump vec4 f;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
}
