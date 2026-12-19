attribute vec4 dEQP_Position;
attribute float a_c;
attribute float a_d;
attribute vec3 a_f;
varying mediump float c;
varying mediump float d;
varying mediump vec3 f;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	d = a_d;
	f = a_f;
}
