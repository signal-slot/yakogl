attribute vec4 dEQP_Position;
const float g = vec4(float(1.5) + float(true), sin(-1.5), log(float(331.375)), vec2(14, -2.5).y).psqt.b;
const int f = -5;
const float e = ((6.0 + float(-6.0) - -5.5 * 1.0));
const float d = 2.625;
const float c = -6.0 - (-7.5);
attribute vec2 b;
const vec4 a = vec4((float(float(-5) + float(3.5))), -8, 5, e);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(float(float(-1))), g + (float(f)), e, d * c + b.t) - a;
}
