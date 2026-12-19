attribute vec4 dEQP_Position;
attribute float a_ae;
attribute float a_j;
attribute float a_m;
attribute float a_n;
attribute vec4 a_u;
varying mediump float ae;
varying mediump float j;
varying mediump float m;
varying mediump float n;
varying mediump vec4 u;

void main()
{
	gl_Position = dEQP_Position;
	ae = a_ae;
	j = a_j;
	m = a_m;
	n = a_n;
	u = a_u;
}
