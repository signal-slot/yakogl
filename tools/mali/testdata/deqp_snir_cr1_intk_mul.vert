attribute vec4 dEQP_Position;
attribute float a_n;
varying mediump float n;
void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
}
