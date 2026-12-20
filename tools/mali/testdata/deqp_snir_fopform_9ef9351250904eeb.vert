attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec4 a_f;
attribute float a_l;
varying mediump float d;
varying mediump vec4 f;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
	l = a_l;
}
