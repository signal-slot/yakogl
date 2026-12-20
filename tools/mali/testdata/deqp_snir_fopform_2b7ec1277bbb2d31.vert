attribute vec4 dEQP_Position;
attribute vec4 a_h;
attribute vec4 a_g;
attribute float a_c;
attribute float a_d;
varying mediump vec4 h;
varying mediump vec4 g;
varying mediump float c;
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	g = a_g;
	c = a_c;
	d = a_d;
}
