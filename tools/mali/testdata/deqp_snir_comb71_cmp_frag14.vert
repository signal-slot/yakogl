attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_h;
attribute float a_l;
attribute float a_n;
varying mediump float c;
varying mediump float h;
varying mediump float l;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	l = a_l;
	n = a_n;
}
