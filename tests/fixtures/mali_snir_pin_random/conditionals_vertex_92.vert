attribute vec4 dEQP_Position;
const int a = int(-1) - int(3.0) - ivec2(-6, -13).r;
const float b = float(float(float(-1.5)));
attribute float c;
ivec2 d = ivec2(true, a).ts;
ivec2 e = (ivec2(5, -2)) * ivec3(1, b, 1).rb;
const vec4 j = vec4(int(1.0), float(-6.5), -11, int(12)) * (vec4(1.0, -1, 1.0, 0.25));
const vec4 i = vec4(int(false), int(2), b, float(-2)) + vec4(0, float(-3.0), float(6.0), 5.5);
const bool h = float(-6.25) - -6.0 < float(2.5) + float(-4.5);
const float g = vec4(b, -8, a, b).g + (float(3.5));
attribute float f;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(true, 2, 10.5, 6.0) + vec4(-4.0, 1.5, -5, -7.5) - vec4(-2, 3.25, 5, -3.0).qtps;
	vec2 k = vec2(a, a) + vec2(true, a) * vec2(h, h);
	d = (ivec4(7.75, -1, true, true).rg);
	if ((a) == a)
	{
		k = vec2(c, f).st * vec2(int(h), -1);
		v_color = j + i + (vec4(h, g, 7, f));
		v_color = v_color;
	}
	else 
		v_color = vec4(e == d, int(true) - int(c), float(0), float(b) + float(a));
}
