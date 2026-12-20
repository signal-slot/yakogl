attribute vec4 dEQP_Position;
attribute vec4 a_j;
attribute float a_d;
attribute float a_g;
attribute vec4 a_i;
varying mediump vec4 j;
varying mediump float d;
varying mediump float g;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	d = a_d;
	g = a_g;
	i = a_i;
}
