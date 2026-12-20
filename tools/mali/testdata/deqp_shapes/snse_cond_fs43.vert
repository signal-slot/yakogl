attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_g;
attribute float a_i;
attribute vec3 a_k;
attribute vec3 a_l;
attribute float a_m;
varying mediump float e;
varying mediump float g;
varying mediump float i;
varying mediump vec3 k;
varying mediump vec3 l;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	g = a_g;
	i = a_i;
	k = a_k;
	l = a_l;
	m = a_m;
}
