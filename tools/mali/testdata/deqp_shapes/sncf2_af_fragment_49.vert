attribute vec4 dEQP_Position;
attribute vec4 a_y;
attribute vec4 a_u;
varying mediump vec4 y;
varying mediump vec4 u;

void main()
{
	gl_Position = dEQP_Position;
	y = a_y;
	u = a_u;
}
