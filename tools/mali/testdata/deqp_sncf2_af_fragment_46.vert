attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_j;
attribute float a_n;
attribute float a_p;
attribute float a_s;
attribute float a_u;
attribute float a_w;
varying mediump float e;
varying mediump float j;
varying mediump float n;
varying mediump float p;
varying mediump float s;
varying mediump float u;
varying mediump float w;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	j = a_j;
	n = a_n;
	p = a_p;
	s = a_s;
	u = a_u;
	w = a_w;
}
