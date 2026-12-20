attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_f;
attribute float a_k;
varying mediump float d;
varying mediump float f;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
	k = a_k;
}
