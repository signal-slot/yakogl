attribute vec4 dEQP_Position;
attribute float a_u;
attribute float a_r;
attribute vec4 a_b;
attribute float a_k;
attribute float a_l;
attribute float a_o;
varying mediump float u;
varying mediump float r;
varying mediump vec4 b;
varying mediump float k;
varying mediump float l;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	u = a_u;
	r = a_r;
	b = a_b;
	k = a_k;
	l = a_l;
	o = a_o;
}
