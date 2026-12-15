attribute vec4 dEQP_Position;
attribute vec3 a_c;
attribute float a_e;
varying mediump vec3 c;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	e = a_e;
}
