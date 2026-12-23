attribute vec4 dEQP_Position;
const vec4 k = vec4(float(-7.5), -6.0, float(-17.5), 13.0).xzyw;
const int a = ivec2(float(-1), float(-1)).y;
int b = ivec3(true, int(1), bool(true)).y;
int c = int(true) - int(3.0) + ivec4(a, 10.0, true, 1.0).q;
const vec4 d = (vec4(7, 7.625, -3.25, -3.25) * vec4(-0.5, a, -2.0, 2.0));
const int e = int(-1);
const float f = float((float(3.0)));
attribute float g;
const float h = -4.5 - float(-6.5) - 2.5;
const int i = -11 * 1 + ivec3(true, true, 4).b;
vec3 j = vec3(float(2), float(-9), int(-17)) - vec3(-6.35, -13, -9.2).stp;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (k);
	b = -3;
	j = j;
	v_color = v_color + vec4(i, h, 7.0, -6.0).rbga;
	true;
	v_color = v_color + vec4(6.5, g, f, e) - d.ywxz;
	v_color = atan(v_color) * (vec4(a, c, b, a));
	v_color = sin(tan(v_color));
	v_color = atan(atan(v_color));
}
