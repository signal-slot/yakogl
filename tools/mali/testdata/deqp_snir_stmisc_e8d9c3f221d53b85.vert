attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec3 a_h;
attribute float a_u;
attribute vec2 a_p;
attribute float a_o;
attribute vec4 a_aa;
attribute float a_ab;
varying mediump float a;
varying mediump vec3 h;
varying mediump float u;
varying mediump vec2 p;
varying mediump float o;
varying mediump vec4 aa;
varying mediump float ab;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	h = a_h;
	u = a_u;
	p = a_p;
	o = a_o;
	aa = a_aa;
	ab = a_ab;
}
