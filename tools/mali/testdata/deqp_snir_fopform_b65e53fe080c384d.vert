attribute vec4 dEQP_Position;
attribute vec4 a_o;
attribute float a_c;
attribute float a_l;
varying mediump vec4 o;
varying mediump float c;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	o = a_o;
	c = a_c;
	l = a_l;
}
