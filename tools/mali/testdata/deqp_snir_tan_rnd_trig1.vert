attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_g;
attribute vec4 a_i;
varying mediump float c;
varying mediump float g;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	g = a_g;
	i = a_i;
}
