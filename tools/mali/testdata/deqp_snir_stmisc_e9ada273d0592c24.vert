attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec4 a_d;
attribute float a_j;
attribute float a_l;
attribute vec4 a_m;
attribute float a_s;
varying mediump float c;
varying mediump vec4 d;
varying mediump float j;
varying mediump float l;
varying mediump vec4 m;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	j = a_j;
	l = a_l;
	m = a_m;
	s = a_s;
}
