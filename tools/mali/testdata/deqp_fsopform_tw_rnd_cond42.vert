attribute vec4 dEQP_Position;
attribute float a_h;
attribute float a_a;
varying mediump float h;
varying mediump float a;

void main()
{
	gl_Position = dEQP_Position;
	h = a_h;
	a = a_a;
}
