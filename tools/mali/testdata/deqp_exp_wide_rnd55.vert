attribute vec4 dEQP_Position;
attribute float a_g;
attribute float a_j;
attribute vec4 a_l;
attribute float a_m;
varying mediump float g;
varying mediump float j;
varying mediump vec4 l;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	j = a_j;
	l = a_l;
	m = a_m;
}
