attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec4 a_i;
attribute float a_l;
attribute float a_q;
attribute vec2 a_r;
varying mediump float d;
varying mediump vec4 i;
varying mediump float l;
varying mediump float q;
varying mediump vec2 r;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	i = a_i;
	l = a_l;
	q = a_q;
	r = a_r;
}
