attribute vec4 dEQP_Position;
attribute vec3 a_g;
varying mediump vec3 g;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
}
