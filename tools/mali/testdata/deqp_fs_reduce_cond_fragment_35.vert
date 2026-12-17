attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec3 a_f;
varying mediump float c;
varying mediump vec3 f;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	f = a_f;
}
