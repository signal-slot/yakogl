attribute vec4 dEQP_Position;
attribute float a_d;
attribute vec3 a_h;
attribute float a_v;
attribute float a_al;
attribute vec4 a_aj;
varying mediump float d;
varying mediump vec3 h;
varying mediump float v;
varying mediump float al;
varying mediump vec4 aj;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	h = a_h;
	v = a_v;
	al = a_al;
	aj = a_aj;
}
