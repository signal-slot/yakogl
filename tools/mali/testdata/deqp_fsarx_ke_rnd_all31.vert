attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_h;
attribute float a_i;
attribute float a_j;
varying mediump float e;
varying mediump float h;
varying mediump float i;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	h = a_h;
	i = a_i;
	j = a_j;
}
