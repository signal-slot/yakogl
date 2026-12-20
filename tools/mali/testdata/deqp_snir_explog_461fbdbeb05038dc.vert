attribute vec4 dEQP_Position;
attribute float a_i;
attribute vec4 a_l;
attribute float a_n;
varying mediump float i;
varying mediump vec4 l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	l = a_l;
	n = a_n;
}
