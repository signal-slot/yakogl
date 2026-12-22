attribute vec4 dEQP_Position;
attribute float a_l;
attribute float a_o;
varying mediump float l;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	l = a_l;
	o = a_o;
}
