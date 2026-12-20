attribute vec4 dEQP_Position;
attribute vec4 e;
const float d = log(float(192.375) + float(14));
const float a = float(int(-2.0)) - (float(-1.25));
const bool b = bool(int(8.0) + int(-7.0));
uniform mediump int c;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = e.arbg - vec4(8.0, d, float(d), false);
	true;
	v_color = exp2(v_color * vec4(c, b, a, -0.25));
	v_color = sqrt(v_color);
}
