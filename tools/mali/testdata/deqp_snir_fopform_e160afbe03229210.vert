attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_d;
attribute float a_j;
attribute float a_o;
attribute float a_q;
attribute float a_s;
attribute float a_v;
varying mediump float a;
varying mediump float d;
varying mediump float j;
varying mediump float o;
varying mediump float q;
varying mediump float s;
varying mediump float v;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	j = a_j;
	o = a_o;
	q = a_q;
	s = a_s;
	v = a_v;
}
