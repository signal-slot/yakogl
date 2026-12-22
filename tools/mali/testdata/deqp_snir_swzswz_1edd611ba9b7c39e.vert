attribute vec4 dEQP_Position;
attribute vec3 a_b;
attribute vec3 a_c;
attribute vec4 a_f;
attribute float a_d;
attribute float a_j;
attribute vec4 a_l;
attribute float a_z;
varying mediump vec3 b;
varying mediump vec3 c;
varying mediump vec4 f;
varying mediump float d;
varying mediump float j;
varying mediump vec4 l;
varying mediump float z;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	f = a_f;
	d = a_d;
	j = a_j;
	l = a_l;
	z = a_z;
}
