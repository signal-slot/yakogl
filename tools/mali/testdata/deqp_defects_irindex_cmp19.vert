attribute vec4 dEQP_Position;
attribute vec4 a_d;
attribute float a_g;
varying mediump vec4 d;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	g = a_g;
}
