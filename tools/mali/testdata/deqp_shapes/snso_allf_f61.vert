attribute vec4 dEQP_Position;
attribute float a_ac;
attribute float a_ab;
attribute float a_aa;
attribute float a_t;
attribute vec4 a_k;
varying mediump float ac;
varying mediump float ab;
varying mediump float aa;
varying mediump float t;
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	ac = a_ac;
	ab = a_ab;
	aa = a_aa;
	t = a_t;
	k = a_k;
}
