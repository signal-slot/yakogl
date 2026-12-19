attribute vec4 dEQP_Position;
attribute float n;
uniform highp float o;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = n < 0.0 * o ? 1.0 : 0.5;
}
