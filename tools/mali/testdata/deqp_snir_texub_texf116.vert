attribute vec4 dEQP_Position;
attribute float a_j;
attribute vec3 a_k;
varying mediump float j;
varying mediump vec3 k;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	k = a_k;
}
