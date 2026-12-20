attribute vec4 dEQP_Position;
attribute vec3 a_j;
attribute float a_h;
attribute float a_e;
attribute vec2 a_o;
attribute float a_q;
varying mediump vec3 j;
varying mediump float h;
varying mediump float e;
varying mediump vec2 o;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	h = a_h;
	e = a_e;
	o = a_o;
	q = a_q;
}
