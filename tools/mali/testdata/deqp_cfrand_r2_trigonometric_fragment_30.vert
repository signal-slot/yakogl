attribute vec4 dEQP_Position;
attribute float a_o;
attribute float a_f;
attribute float a_n;
varying mediump float o;
varying mediump float f;
varying mediump float n;

void main()
{
	gl_Position = dEQP_Position;
	o = a_o;
	f = a_f;
	n = a_n;
}
