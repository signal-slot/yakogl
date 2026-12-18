attribute vec4 dEQP_Position;
attribute vec3 a_c;
attribute vec4 a_e;
varying mediump vec3 c;
varying mediump vec4 e;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
}
