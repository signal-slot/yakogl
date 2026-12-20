attribute vec4 dEQP_Position;
attribute vec4 a_v;
varying mediump vec4 v;

void main()
{
	gl_Position = dEQP_Position;
	v = a_v;
}
