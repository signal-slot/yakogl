attribute vec4 dEQP_Position;
attribute float a_i;
attribute float a_m;
attribute float a_y;
attribute vec4 a_q;
varying mediump float i;
varying mediump float m;
varying mediump float y;
varying mediump vec4 q;

void main()
{
	gl_Position = dEQP_Position;
	i = a_i;
	m = a_m;
	y = a_y;
	q = a_q;
}
