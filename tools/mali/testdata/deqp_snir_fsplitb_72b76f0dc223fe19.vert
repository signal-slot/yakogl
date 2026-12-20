attribute vec4 dEQP_Position;
ivec2 a = (ivec4(1, true, true, true).ps);
ivec2 b = ivec2(float(-3), int(-2)) * ivec2(float(1.0), float(1.0));
int c = (int(-11) - -6);
const bool d = -3.5 - float(-4) > (-1.5);
float e = (-0.25) + (0.5);
const float f = vec2(d, -1.5).st.y;
const vec2 g = ((vec2(1.5, -1)));
const int h = 6 + -8;
bool i = int(int(5.75)) >= (int(5));
const float j = 5.25;
attribute float k;
const ivec2 l = ivec2(true, 1.0) * (ivec2(1.0, d));
const float m = float(-10 + int(-5.0));
attribute float n;
float o = (vec3(false, -10.75, m)).g;
attribute float p;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(8.0, 4.25, 6.5, -16) * vec4(-1.0, -1.75, 1, e) - (vec4(-8.5, -7.5, 6.5, c));
	if (ivec4(h, c, k, true).wzx != ivec3(0, 10, c) - ivec3(e, 7.0, -2.0))
	{
		i = (float(e) < float(0));
		o = (float(o));
	}
	else 
	{
		v_color = vec4(1, 6.0, 0.75, 1).xywz + vec4(0, 3.375, -2, false) * vec4(f, -1.75, 0.25, e);
		b = b * l * (a);
		e = float(6) - k + vec2(p, -3).t;
		e = e;
	}
	if ((p) > o + n)
		if (false)
			a = ivec2(m, int(0)) * l;
		else 
			i = k > (j);
	else if (vec2(h, f) != g * vec2(f, e))
		a = ivec2(bool(d), c) - b;
}
