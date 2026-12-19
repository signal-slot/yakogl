attribute vec4 dEQP_Position;
attribute float af;
varying mediump float c;
void main()
{
	gl_Position = dEQP_Position;
	c = 0.5;
}
