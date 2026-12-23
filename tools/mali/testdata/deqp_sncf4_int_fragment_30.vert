attribute vec4 dEQP_Position;
attribute vec2 a_k;
attribute float a_m;
attribute float a_q;
attribute float a_r;
attribute float a_t;
attribute float a_ak;
attribute vec3 a_ac;
varying mediump vec2 k;
varying mediump float m;
varying mediump float q;
varying mediump float r;
varying mediump float t;
varying mediump float ak;
varying mediump vec3 ac;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	m = a_m;
	q = a_q;
	r = a_r;
	t = a_t;
	ak = a_ak;
	ac = a_ac;
}
