attribute vec4 dEQP_Position;
attribute float f;
const int e = ivec4(true, int(-2), bool(1.0), bool(true)).y;
attribute float d;
uniform mediump int c;
attribute float b;
float a = log(exp2(float(true)));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(f, e, d, float(c)) * vec4(b, 1, 0.25, float(a));
	v_color = exp2(v_color);
	v_color = v_color;
}
