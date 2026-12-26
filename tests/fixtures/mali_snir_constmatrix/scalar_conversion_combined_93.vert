attribute vec4 dEQP_Position;
const float h = float(33.0);
varying mediump float f;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = -5.75;
	f = h - (g);
	f = f * -0.25 * -1.25;
	false;
	g = g * float(float(-1.25));
}
