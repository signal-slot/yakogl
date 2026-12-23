attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_i;
attribute float a_k;
attribute float a_l;
attribute float a_q;
varying mediump float d;
varying mediump float i;
varying mediump float k;
varying mediump float l;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	i = a_i;
	k = a_k;
	l = a_l;
	q = a_q;
}
