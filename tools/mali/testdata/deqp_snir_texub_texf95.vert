attribute vec4 dEQP_Position;
attribute float a_g;
attribute vec2 a_i;
attribute float a_k;
attribute float a_m;
varying mediump float g;
varying mediump vec2 i;
varying mediump float k;
varying mediump float m;

void main()
{
	gl_Position = dEQP_Position;
	g = a_g;
	i = a_i;
	k = a_k;
	m = a_m;
}
