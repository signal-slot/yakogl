attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec3 a_h;
attribute vec2 a_l;
attribute float a_p;
attribute float a_aa;
attribute float a_ac;
attribute float a_ad;
varying mediump float c;
varying mediump vec3 h;
varying mediump vec2 l;
varying mediump float p;
varying mediump float aa;
varying mediump float ac;
varying mediump float ad;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	l = a_l;
	p = a_p;
	aa = a_aa;
	ac = a_ac;
	ad = a_ad;
}
