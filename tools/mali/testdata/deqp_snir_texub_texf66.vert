attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_d;
attribute vec4 a_g;
attribute float a_h;
attribute float a_j;
varying mediump float b;
varying mediump float d;
varying mediump vec4 g;
varying mediump float h;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	d = a_d;
	g = a_g;
	h = a_h;
	j = a_j;
}
