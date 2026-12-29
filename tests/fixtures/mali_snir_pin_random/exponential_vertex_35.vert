attribute vec4 dEQP_Position;
attribute vec4 c;
const float b = log(float(49) - float(4.875));
attribute float a;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = exp(c - vec4(-4, b, a, -4));
}
