attribute vec4 dEQP_Position;
attribute vec4 a_m;
attribute vec4 a_f;
attribute float a_i;
attribute vec4 a_j;
attribute float a_k;
attribute float a_l;
varying mediump vec4 m;
varying mediump vec4 f;
varying mediump float i;
varying mediump vec4 j;
varying mediump float k;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	m = a_m;
	f = a_f;
	i = a_i;
	j = a_j;
	k = a_k;
	l = a_l;
}
