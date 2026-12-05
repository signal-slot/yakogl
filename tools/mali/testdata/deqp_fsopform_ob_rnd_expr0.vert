attribute vec4 dEQP_Position;
attribute vec4 a_e;
attribute float a_f;
attribute float a_g;
attribute float a_i;
attribute vec4 a_j;
varying mediump vec4 e;
varying mediump float f;
varying mediump float g;
varying mediump float i;
varying mediump vec4 j;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	f = a_f;
	g = a_g;
	i = a_i;
	j = a_j;
}
