attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_d;
attribute vec3 a_o;
attribute float a_q;
varying mediump float a;
varying mediump vec4 d;
varying mediump vec3 o;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	o = a_o;
	q = a_q;
}
