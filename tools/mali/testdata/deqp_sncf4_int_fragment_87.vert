attribute vec4 dEQP_Position;
attribute vec4 a_b;
attribute float a_ab;
attribute float a_z;
attribute float a_v;
attribute float a_s;
attribute float a_r;
attribute vec3 a_p;
varying mediump vec4 b;
varying mediump float ab;
varying mediump float z;
varying mediump float v;
varying mediump float s;
varying mediump float r;
varying mediump vec3 p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	ab = a_ab;
	z = a_z;
	v = a_v;
	s = a_s;
	r = a_r;
	p = a_p;
}
