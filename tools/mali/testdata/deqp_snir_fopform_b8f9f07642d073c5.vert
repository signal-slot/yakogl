attribute vec4 dEQP_Position;
attribute vec4 a_l;
attribute float a_o;
varying mediump vec4 l;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	l = a_l;
	o = a_o;
}
