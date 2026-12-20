attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_h;
attribute float a_i;
attribute vec4 a_j;
attribute float a_m;
attribute vec4 a_o;
varying mediump float c;
varying mediump float h;
varying mediump float i;
varying mediump vec4 j;
varying mediump float m;
varying mediump vec4 o;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	h = a_h;
	i = a_i;
	j = a_j;
	m = a_m;
	o = a_o;
}
