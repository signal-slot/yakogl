attribute vec4 dEQP_Position;
attribute float n;
uniform mediump float o;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = n < float(false) * o ? 1.0 : 0.5;
}
