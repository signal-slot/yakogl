attribute vec4 dEQP_Position;
attribute float q;
attribute float p;
const float o = vec4(-8.5, false, -1.5, true).z;
varying mediump float m;
varying mediump float l;
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	m = 0.0 * q;
	l = p;
	b = (float(o));
}
