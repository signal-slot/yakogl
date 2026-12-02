attribute vec4 dEQP_Position;
attribute vec3 a_c;
attribute vec3 a_l;
varying mediump vec3 c;
varying mediump vec3 l;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	l = a_l;
}
