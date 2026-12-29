attribute vec4 dEQP_Position;
const float n = float(float(0.75) + -0.5);
varying mediump float d;

void main()
{
	gl_Position = dEQP_Position;
	d = n;
}
