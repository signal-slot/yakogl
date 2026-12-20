attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec4 a_d;
attribute float a_f;
attribute float a_k;
varying mediump float c;
varying mediump vec4 d;
varying mediump float f;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	f = a_f;
	k = a_k;
}
