attribute vec4 dEQP_Position;
attribute vec4 a_f;
attribute vec4 a_g;
attribute vec3 a_i;
varying mediump vec4 f;
varying mediump vec4 g;
varying mediump vec3 i;

void main()
{
	gl_Position = dEQP_Position;
	f = a_f;
	g = a_g;
	i = a_i;
}
