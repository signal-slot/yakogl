attribute vec4 dEQP_Position;
attribute vec4 a_g;
attribute float a_h;
attribute vec3 a_i;
attribute float a_n;
attribute float a_s;
attribute vec4 a_ad;
attribute vec4 a_ac;
varying mediump vec4 g;
varying mediump float h;
varying mediump vec3 i;
varying mediump float n;
varying mediump float s;
varying mediump vec4 ad;
varying mediump vec4 ac;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	h = a_h;
	i = a_i;
	n = a_n;
	s = a_s;
	ad = a_ad;
	ac = a_ac;
}
