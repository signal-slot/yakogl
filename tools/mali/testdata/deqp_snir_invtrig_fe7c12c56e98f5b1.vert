attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec3 a_f;
attribute vec3 a_g;
attribute vec4 a_h;
varying mediump float a;
varying mediump vec3 f;
varying mediump vec3 g;
varying mediump vec4 h;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	f = a_f;
	g = a_g;
	h = a_h;
}
