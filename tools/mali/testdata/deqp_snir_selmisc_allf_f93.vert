attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_m;
attribute vec3 a_r;
attribute float a_y;
attribute float a_af;
attribute vec4 a_ae;
varying mediump float d;
varying mediump float m;
varying mediump vec3 r;
varying mediump float y;
varying mediump float af;
varying mediump vec4 ae;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	m = a_m;
	r = a_r;
	y = a_y;
	af = a_af;
	ae = a_ae;
}
