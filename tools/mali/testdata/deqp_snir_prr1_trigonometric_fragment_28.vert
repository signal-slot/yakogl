attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute float a_g;
attribute float a_i;
attribute float a_k;
varying mediump float c;
varying mediump float d;
varying mediump float g;
varying mediump float i;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	g = a_g;
	i = a_i;
	k = a_k;
}
