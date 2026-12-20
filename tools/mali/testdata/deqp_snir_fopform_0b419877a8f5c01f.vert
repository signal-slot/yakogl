attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_d;
attribute float a_h;
attribute float a_i;
attribute float a_j;
varying mediump float a;
varying mediump vec4 d;
varying mediump float h;
varying mediump float i;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	h = a_h;
	i = a_i;
	j = a_j;
}
