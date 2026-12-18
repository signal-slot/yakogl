attribute vec4 dEQP_Position;
attribute vec4 a_f;
attribute vec4 a_h;
varying mediump vec4 f;
varying mediump vec4 h;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	h = a_h;
}
