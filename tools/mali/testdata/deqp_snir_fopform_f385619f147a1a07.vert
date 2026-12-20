attribute vec4 dEQP_Position;
attribute float m;
varying mediump float k;
varying mediump float c;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	k = -0.125 * (float(-1));
	c = -1.25;
	h = 6.5 - m * 0.25;
}
