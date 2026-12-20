attribute vec4 dEQP_Position;
attribute float a_f;
attribute vec4 a_n;
attribute float a_s;
varying mediump float f;
varying mediump vec4 n;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	n = a_n;
	s = a_s;
}
