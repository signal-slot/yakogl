attribute vec4 dEQP_Position;
attribute vec3 a_e;
attribute vec4 a_f;
attribute float a_j;
attribute float a_l;
attribute vec3 a_n;
varying mediump vec3 e;
varying mediump vec4 f;
varying mediump float j;
varying mediump float l;
varying mediump vec3 n;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	f = a_f;
	j = a_j;
	l = a_l;
	n = a_n;
}
