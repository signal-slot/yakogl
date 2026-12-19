attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec4 a_d;
attribute vec4 a_g;
attribute vec4 a_j;
varying mediump float c;
varying mediump vec4 d;
varying mediump vec4 g;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	j = a_j;
}
