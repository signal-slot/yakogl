attribute vec4 dEQP_Position;
attribute vec3 a_c;
attribute vec3 a_d;
attribute float a_g;
attribute float a_h;
attribute vec4 a_m;
varying mediump vec3 c;
varying mediump vec3 d;
varying mediump float g;
varying mediump float h;
varying mediump vec4 m;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	h = a_h;
	m = a_m;
}
