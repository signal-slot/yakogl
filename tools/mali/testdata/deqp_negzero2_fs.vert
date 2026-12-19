attribute vec4 dEQP_Position;
attribute float n;
varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = n;
}
