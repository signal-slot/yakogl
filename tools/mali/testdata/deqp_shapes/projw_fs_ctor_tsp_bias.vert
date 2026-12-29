attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute vec4 a_g;
attribute vec2 a_o;
varying mediump float c;
varying mediump float d;
varying mediump vec4 g;
varying mediump vec2 o;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	o = a_o;
}
