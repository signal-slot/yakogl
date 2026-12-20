attribute vec4 dEQP_Position;
attribute float a_h;
attribute float a_g;
varying mediump float h;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	g = a_g;
}
