attribute vec4 dEQP_Position;
attribute float a_j;
attribute vec3 a_i;
attribute float a_h;
varying mediump float j;
varying mediump vec3 i;
varying mediump float h;

void main()
{
	gl_Position = dEQP_Position;
	j = a_j;
	i = a_i;
	h = a_h;
}
