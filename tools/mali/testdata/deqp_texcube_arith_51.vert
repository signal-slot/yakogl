attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec3 a_h;
attribute float a_m;
varying mediump float d;
varying mediump vec3 h;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	h = a_h;
	m = a_m;
}
