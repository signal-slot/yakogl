attribute vec4 dEQP_Position;
attribute float a_n;
attribute float a_k;
attribute float a_i;
attribute float a_h;
attribute vec3 a_f;
attribute float a_d;
attribute vec3 a_b;
varying mediump float n;
varying mediump float k;
varying mediump float i;
varying mediump float h;
varying mediump vec3 f;
varying mediump float d;
varying mediump vec3 b;

void main()
{
	gl_Position = dEQP_Position;
	n = a_n;
	k = a_k;
	i = a_i;
	h = a_h;
	f = a_f;
	d = a_d;
	b = a_b;
}
