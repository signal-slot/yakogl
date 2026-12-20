attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute vec4 a_i;
varying mediump vec4 c;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	i = a_i;
}
