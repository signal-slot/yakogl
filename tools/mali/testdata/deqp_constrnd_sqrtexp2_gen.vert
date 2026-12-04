attribute vec4 dEQP_Position;
attribute float c;
uniform float u;
varying vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(sqrt(exp2(c)), sqrt(exp2(u)), c, u);
}
