attribute vec4 dEQP_Position;
attribute float a_j;
attribute float a_k;
attribute vec2 a_o;
varying mediump float j;
varying mediump float k;
varying mediump vec2 o;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	k = a_k;
	o = a_o;
}
