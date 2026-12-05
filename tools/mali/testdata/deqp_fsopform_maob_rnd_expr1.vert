attribute vec4 dEQP_Position;
attribute float a_f;
attribute float a_p;
attribute float a_q;
attribute float a_r;
attribute float a_t;
varying mediump float f;
varying mediump float p;
varying mediump float q;
varying mediump float r;
varying mediump float t;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	p = a_p;
	q = a_q;
	r = a_r;
	t = a_t;
}
