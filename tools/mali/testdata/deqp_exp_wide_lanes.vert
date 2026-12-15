attribute vec4 dEQP_Position;
attribute float a_o;
varying mediump float o;
void main()
{
	gl_Position = dEQP_Position;
	o = a_o;
}
