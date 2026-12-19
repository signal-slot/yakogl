attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_h;
attribute float a_l;
attribute vec4 a_m;
attribute float a_o;
attribute vec3 a_p;
varying mediump float c;
varying mediump float h;
varying mediump float l;
varying mediump vec4 m;
varying mediump float o;
varying mediump vec3 p;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	l = a_l;
	m = a_m;
	o = a_o;
	p = a_p;
}
