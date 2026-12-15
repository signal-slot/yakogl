attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_f;
attribute float a_j;
attribute float a_n;
attribute float a_r;
varying mediump float e;
varying mediump float f;
varying mediump float j;
varying mediump float n;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	f = a_f;
	j = a_j;
	n = a_n;
	r = a_r;
}
