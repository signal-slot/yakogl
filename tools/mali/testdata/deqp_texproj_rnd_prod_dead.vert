attribute vec4 dEQP_Position;
attribute vec3 a_d;
attribute float a_f;
attribute float a_i;
attribute vec2 a_k;
attribute float a_p;
attribute float a_q;
varying mediump vec3 d;
varying mediump float f;
varying mediump float i;
varying mediump vec2 k;
varying mediump float p;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	f = a_f;
	i = a_i;
	k = a_k;
	p = a_p;
	q = a_q;
}
