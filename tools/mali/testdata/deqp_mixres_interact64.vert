attribute vec4 dEQP_Position;
uniform mediump int i;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	e = float(i);
}
