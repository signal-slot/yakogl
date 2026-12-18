attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec2 a_g;
attribute float a_h;
attribute vec3 a_r;
attribute vec4 a_n;
attribute vec4 a_ae;
varying mediump float b;
varying mediump vec2 g;
varying mediump float h;
varying mediump vec3 r;
varying mediump vec4 n;
varying mediump vec4 ae;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	g = a_g;
	h = a_h;
	r = a_r;
	n = a_n;
	ae = a_ae;
}
