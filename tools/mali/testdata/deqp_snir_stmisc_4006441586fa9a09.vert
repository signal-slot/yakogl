attribute vec4 dEQP_Position;
attribute vec2 a_e;
attribute float a_g;
attribute float a_j;
attribute vec3 a_n;
attribute float a_o;
attribute float a_r;
attribute float a_s;
varying mediump vec2 e;
varying mediump float g;
varying mediump float j;
varying mediump vec3 n;
varying mediump float o;
varying mediump float r;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	g = a_g;
	j = a_j;
	n = a_n;
	o = a_o;
	r = a_r;
	s = a_s;
}
