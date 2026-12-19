attribute vec4 dEQP_Position;
attribute vec4 a_f;
varying mediump vec4 f;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
}
