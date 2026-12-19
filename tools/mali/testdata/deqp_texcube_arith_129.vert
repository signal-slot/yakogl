attribute vec4 dEQP_Position;
attribute vec2 a_b;
attribute float a_c;
attribute vec3 a_d;
attribute vec4 a_k;
attribute float a_p;
varying mediump vec2 b;
varying mediump float c;
varying mediump vec3 d;
varying mediump vec4 k;
varying mediump float p;

void main()
{
	gl_Position = dEQP_Position;
	b = a_b;
	c = a_c;
	d = a_d;
	k = a_k;
	p = a_p;
}
