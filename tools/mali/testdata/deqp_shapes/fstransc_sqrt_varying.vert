attribute vec4 dEQP_Position;
attribute vec4 a_d;
varying mediump vec4 d;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
}
