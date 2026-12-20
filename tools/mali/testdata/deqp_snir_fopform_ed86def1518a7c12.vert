attribute vec4 dEQP_Position;
attribute float a_g;
attribute float a_n;
attribute float a_s;
varying mediump float g;
varying mediump float n;
varying mediump float s;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	n = a_n;
	s = a_s;
}
