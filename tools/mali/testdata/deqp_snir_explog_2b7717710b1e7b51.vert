attribute vec4 dEQP_Position;
attribute vec4 a_e;
varying mediump vec4 e;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
}
