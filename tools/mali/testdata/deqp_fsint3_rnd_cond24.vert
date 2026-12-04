attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_g;
attribute vec4 a_i;
attribute float a_j;
attribute vec2 a_p;
attribute vec2 a_o;
varying mediump float c;
varying mediump float g;
varying mediump vec4 i;
varying mediump float j;
varying mediump vec2 p;
varying mediump vec2 o;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	g = a_g;
	i = a_i;
	j = a_j;
	p = a_p;
	o = a_o;
}
