attribute vec4 dEQP_Position;
attribute float a_s;
attribute float a_c;
attribute float a_d;
attribute vec4 a_m;
attribute float a_n;
varying mediump float s;
varying mediump float c;
varying mediump float d;
varying mediump vec4 m;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	s = a_s;
	c = a_c;
	d = a_d;
	m = a_m;
	n = a_n;
}
