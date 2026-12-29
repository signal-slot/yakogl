attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec3 a_k;
attribute float a_m;
attribute float a_x;
attribute vec3 a_w;
attribute float a_v;
attribute float a_u;
varying mediump float d;
varying mediump vec3 k;
varying mediump float m;
varying mediump float x;
varying mediump vec3 w;
varying mediump float v;
varying mediump float u;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	k = a_k;
	m = a_m;
	x = a_x;
	w = a_w;
	v = a_v;
	u = a_u;
}
