attribute vec4 dEQP_Position;
attribute float a_b;
attribute vec3 a_j;
varying mediump float b;
varying mediump vec3 j;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	j = a_j;
}
