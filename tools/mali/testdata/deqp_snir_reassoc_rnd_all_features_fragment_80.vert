attribute vec4 dEQP_Position;
attribute float a_f;
attribute float a_m;
attribute float a_p;
attribute float a_t;
attribute vec4 a_w;
attribute float a_aa;
attribute vec4 a_ac;
varying mediump float f;
varying mediump float m;
varying mediump float p;
varying mediump float t;
varying mediump vec4 w;
varying mediump float aa;
varying mediump vec4 ac;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	m = a_m;
	p = a_p;
	t = a_t;
	w = a_w;
	aa = a_aa;
	ac = a_ac;
}
