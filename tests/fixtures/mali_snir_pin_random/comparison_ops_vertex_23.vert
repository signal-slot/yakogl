attribute vec4 dEQP_Position;
int k = int((int(-8.25)));
const ivec2 a = ivec2((int(0.0)), (false));
const ivec2 b = ivec2(-1, 10.0) + ivec2(false, -3.0) - ivec2(-2.0, 6.0);
const ivec2 c = ivec2(1, int(-7)) - ivec2(float(0.0), -8);
const bool d = 6 - int(8) >= -8 + int(9.0);
vec4 e = vec4((-0.25), -1, 0.25 + -0.5, -4.0 - -2.0);
attribute float f;
const float g = float(-3.0) + -4.0 * -1.0;
const vec4 h = vec4(-2, 6.75, float(-3.5), -6.125) - (vec4(0.0, 7.0, -3.5, -6));
const float j = -5.625 + 6.5 * 1.0;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4((float(-6.25)), int(float(1)), float(-5.0) + float(0.5), float(k));
	v_color = v_color;
	float i = f;
	v_color = vec4(22.0, j, -2.25, 8) * vec4(-0.25, i, 2.0, -1.0) - v_color;
	e = h * e * vec4(bool(g), float(1), int(f), int(2));
	ivec2(d, 0) * c * b == a;
}
