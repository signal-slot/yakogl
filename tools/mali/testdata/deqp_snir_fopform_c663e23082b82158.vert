attribute vec4 dEQP_Position;
attribute float a_d;
attribute float a_i;
attribute float a_k;
attribute vec4 a_m;
varying mediump float d;
varying mediump float i;
varying mediump float k;
varying mediump vec4 m;

void main()
{
	gl_Position = dEQP_Position;
	d = a_d;
	i = a_i;
	k = a_k;
	m = a_m;
}
