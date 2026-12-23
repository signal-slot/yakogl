attribute vec4 dEQP_Position;
attribute vec3 a_n;
attribute vec3 a_m;
attribute float a_b;
attribute float a_e;
attribute vec3 a_g;
attribute float a_j;
attribute float a_k;
varying mediump vec3 n;
varying mediump vec3 m;
varying mediump float b;
varying mediump float e;
varying mediump vec3 g;
varying mediump float j;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
	m = a_m;
	b = a_b;
	e = a_e;
	g = a_g;
	j = a_j;
	k = a_k;
}
