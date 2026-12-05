attribute vec4 dEQP_Position;
attribute float a_i;
attribute float a_m;
varying mediump float i;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	m = a_m;
}
