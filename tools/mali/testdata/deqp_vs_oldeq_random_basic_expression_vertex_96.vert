attribute vec4 dEQP_Position;
const float e = -6.5 - float(7.0) * -1.0;
attribute float d;
float c = float(float(-7.625)) + float(float(7.5));
attribute float a;
attribute float b;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(e) * 2.0, (float(d)), c * 2.0, float(c));
	v_color = (v_color) * (vec4(0.5, -0.0, b, a));
	v_color = v_color;
}
