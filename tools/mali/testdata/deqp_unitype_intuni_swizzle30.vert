attribute vec4 dEQP_Position;
attribute vec4 a_c;
attribute vec4 a_g;
attribute float a_i;
varying mediump vec4 c;
varying mediump vec4 g;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	g = a_g;
	i = a_i;
}
