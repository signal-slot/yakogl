attribute vec4 dEQP_Position;
attribute float ab;
attribute float ac;
varying mediump float b;
varying mediump float c;
void main()
{
	gl_Position = dEQP_Position;
	b = ab;
	c = ac;
}
