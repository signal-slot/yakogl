attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_g;
attribute float a_k;
varying mediump vec4 a;
varying mediump float g;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	g = a_g;
	k = a_k;
}
