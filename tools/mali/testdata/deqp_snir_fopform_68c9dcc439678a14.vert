attribute vec4 dEQP_Position;
attribute float a_b;
attribute float a_c;
attribute float a_d;
attribute float a_f;
attribute float a_g;
attribute float a_i;
attribute float a_j;
varying mediump float b;
varying mediump float c;
varying mediump float d;
varying mediump float f;
varying mediump float g;
varying mediump float i;
varying mediump float j;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	f = a_f;
	g = a_g;
	i = a_i;
	j = a_j;
}
