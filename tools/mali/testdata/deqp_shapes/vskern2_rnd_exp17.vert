attribute vec4 dEQP_Position;
int a = -8 + 6;
attribute float b;
const bool c = ((false));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = sqrt(exp2(vec4(c, b, a, a)));
	v_color = sqrt(v_color);
}
