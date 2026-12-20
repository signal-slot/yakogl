attribute vec4 dEQP_Position;
attribute float a_k;
attribute float a_n;
attribute float a_o;
attribute vec2 a_q;
varying mediump float k;
varying mediump float n;
varying mediump float o;
varying mediump vec2 q;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	n = a_n;
	o = a_o;
	q = a_q;
}
