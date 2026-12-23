attribute vec4 dEQP_Position;
attribute float a_c;
attribute vec4 a_i;
attribute float a_k;
varying mediump float c;
varying mediump vec4 i;
varying mediump float k;

void main()
{
	gl_Position = dEQP_Position;
	c = a_c;
	i = a_i;
	k = a_k;
}
