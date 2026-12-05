attribute vec4 dEQP_Position;
attribute float a_k;
attribute vec4 a_d;
attribute float a_h;
varying mediump float k;
varying mediump vec4 d;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	d = a_d;
	h = a_h;
}
