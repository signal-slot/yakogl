attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_i;
attribute float a_o;
attribute float a_v;
attribute vec3 a_q;
attribute float a_af;
attribute float a_ag;
varying mediump float c;
varying mediump float i;
varying mediump float o;
varying mediump float v;
varying mediump vec3 q;
varying mediump float af;
varying mediump float ag;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	i = a_i;
	o = a_o;
	v = a_v;
	q = a_q;
	af = a_af;
	ag = a_ag;
}
