attribute vec4 dEQP_Position;
attribute float a_g;
attribute vec4 a_k;
varying mediump float g;
varying mediump vec4 k;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	k = a_k;
}
