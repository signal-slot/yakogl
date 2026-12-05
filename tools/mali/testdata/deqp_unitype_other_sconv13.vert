attribute vec4 dEQP_Position;
attribute vec3 a_h;
attribute float a_l;
attribute float a_n;
attribute float a_o;
varying mediump vec3 h;
varying mediump float l;
varying mediump float n;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	l = a_l;
	n = a_n;
	o = a_o;
}
