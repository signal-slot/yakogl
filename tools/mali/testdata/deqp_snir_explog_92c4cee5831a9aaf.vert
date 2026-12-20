attribute vec4 dEQP_Position;
attribute float a_k;
attribute float a_a;
attribute float a_h;
varying mediump float k;
varying mediump float a;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	a = a_a;
	h = a_h;
}
