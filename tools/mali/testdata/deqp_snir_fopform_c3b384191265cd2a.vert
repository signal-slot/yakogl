attribute vec4 dEQP_Position;
attribute float a_a;
attribute vec4 a_d;
attribute vec3 a_i;
attribute float a_r;
varying mediump float a;
varying mediump vec4 d;
varying mediump vec3 i;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	i = a_i;
	r = a_r;
}
