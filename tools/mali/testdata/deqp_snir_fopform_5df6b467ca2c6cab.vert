attribute vec4 dEQP_Position;
attribute float a_f;
attribute vec4 a_i;
attribute float a_l;
varying mediump float f;
varying mediump vec4 i;
varying mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	i = a_i;
	l = a_l;
}
