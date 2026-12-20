attribute vec4 dEQP_Position;
attribute float a_a;
attribute float a_d;
attribute float a_f;
attribute vec4 a_g;
attribute vec4 a_h;
attribute vec4 a_k;
varying mediump float a;
varying mediump float d;
varying mediump float f;
varying mediump vec4 g;
varying mediump vec4 h;
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	f = a_f;
	g = a_g;
	h = a_h;
	k = a_k;
}
