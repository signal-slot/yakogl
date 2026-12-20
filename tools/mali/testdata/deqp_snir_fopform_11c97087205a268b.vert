attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute float a_i;
attribute vec4 a_n;
varying mediump vec4 c;
varying mediump float i;
varying mediump vec4 n;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	i = a_i;
	n = a_n;
}
