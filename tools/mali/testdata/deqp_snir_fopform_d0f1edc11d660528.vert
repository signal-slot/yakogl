attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute vec4 a_l;
varying mediump vec4 c;
varying mediump vec4 l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	l = a_l;
}
