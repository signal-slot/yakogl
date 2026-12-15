attribute vec4 dEQP_Position;
attribute vec3 a_f;
varying mediump vec3 f;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
}
