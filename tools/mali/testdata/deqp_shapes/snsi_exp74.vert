attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_h;
varying mediump float c;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
}
