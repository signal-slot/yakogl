attribute vec4 dEQP_Position;
attribute vec3 a_c;
varying mediump vec3 c;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
}
