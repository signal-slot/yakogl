attribute vec4 dEQP_Position;
attribute float a_g;
attribute float a_h;
attribute float a_i;
varying mediump float g;
varying mediump float h;
varying mediump float i;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	h = a_h;
	i = a_i;
}
