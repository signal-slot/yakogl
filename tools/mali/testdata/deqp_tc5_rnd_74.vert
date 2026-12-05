attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_f;
attribute float a_h;
attribute float a_i;
attribute float a_j;
attribute float a_l;
attribute vec3 a_n;
varying mediump float c;
varying mediump float f;
varying mediump float h;
varying mediump float i;
varying mediump float j;
varying mediump float l;
varying mediump vec3 n;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	f = a_f;
	h = a_h;
	i = a_i;
	j = a_j;
	l = a_l;
	n = a_n;
}
