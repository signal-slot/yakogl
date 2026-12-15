attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec2 a_d;
attribute vec3 a_f;
attribute float a_k;
attribute float a_l;
attribute vec4 a_n;
attribute float a_o;
varying mediump float c;
varying mediump vec2 d;
varying mediump vec3 f;
varying mediump float k;
varying mediump float l;
varying mediump vec4 n;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	f = a_f;
	k = a_k;
	l = a_l;
	n = a_n;
	o = a_o;
}
