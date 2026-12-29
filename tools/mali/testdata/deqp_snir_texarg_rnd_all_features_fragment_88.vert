attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec2 a_h;
attribute vec2 a_n;
attribute vec2 a_o;
attribute float a_ah;
varying mediump float c;
varying mediump vec2 h;
varying mediump vec2 n;
varying mediump vec2 o;
varying mediump float ah;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	n = a_n;
	o = a_o;
	ah = a_ah;
}
