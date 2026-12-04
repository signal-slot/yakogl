attribute vec4 dEQP_Position;
attribute float a_e;
attribute float a_l;
attribute float a_p;
attribute vec2 a_s;
varying mediump float e;
varying mediump float l;
varying mediump float p;
varying mediump vec2 s;

void main()
{
	gl_Position = dEQP_Position;
	e = a_e;
	l = a_l;
	p = a_p;
	s = a_s;
}
