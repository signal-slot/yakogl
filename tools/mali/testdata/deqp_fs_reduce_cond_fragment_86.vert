attribute vec4 dEQP_Position;
attribute vec4 a_a;
attribute float a_d;
attribute float a_f;
attribute float a_k;
attribute vec3 a_n;
attribute vec3 a_o;
varying mediump vec4 a;
varying mediump float d;
varying mediump float f;
varying mediump float k;
varying mediump vec3 n;
varying mediump vec3 o;

void main()
{
	gl_Position = dEQP_Position;
	a = a_a;
	d = a_d;
	f = a_f;
	k = a_k;
	n = a_n;
	o = a_o;
}
