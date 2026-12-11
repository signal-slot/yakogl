attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_h;
attribute vec4 a_j;
attribute vec4 a_l;
varying mediump float c;
varying mediump float h;
varying mediump vec4 j;
varying mediump vec4 l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	j = a_j;
	l = a_l;
}
