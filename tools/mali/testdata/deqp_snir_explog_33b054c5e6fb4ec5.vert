attribute vec4 dEQP_Position;
attribute float a_k;
attribute vec4 a_l;
attribute float a_u;
varying mediump float k;
varying mediump vec4 l;
varying mediump float u;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	l = a_l;
	u = a_u;
}
