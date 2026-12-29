attribute vec4 dEQP_Position;
attribute float a_k;
attribute float a_o;
varying mediump float k;
varying mediump float o;

void main()
{
	gl_Position = dEQP_Position;
	k = a_k;
	o = a_o;
}
