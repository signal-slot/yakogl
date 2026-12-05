attribute vec4 dEQP_Position;
attribute vec4 a_n;
varying mediump vec4 n;

void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
}
