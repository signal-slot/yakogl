attribute vec4 dEQP_Position;
attribute float a_i;
attribute float a_k;
attribute float a_m;
varying mediump float i;
varying mediump float k;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	k = a_k;
	m = a_m;
}
