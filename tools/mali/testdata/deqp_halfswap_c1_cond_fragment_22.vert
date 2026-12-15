attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_f;
attribute vec3 a_h;
attribute float a_i;
attribute vec4 a_j;
attribute float a_n;
attribute float a_m;
varying mediump vec4 a;
varying mediump float f;
varying mediump vec3 h;
varying mediump float i;
varying mediump vec4 j;
varying mediump float n;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	f = a_f;
	h = a_h;
	i = a_i;
	j = a_j;
	n = a_n;
	m = a_m;
}
