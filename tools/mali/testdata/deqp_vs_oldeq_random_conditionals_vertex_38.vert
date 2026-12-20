attribute vec4 dEQP_Position;
attribute float l;
attribute vec4 k;
attribute float a;
const float b = -1.0 * (float(1.0));
attribute float c;
const bool d = 6.25 + float(-5.0) + 0.001 >= 2.5;
vec4 e = ((vec4(b, b, d, b)));
const int f = 1 - int(false) * 1;
attribute float g;
ivec2 h = ((ivec2(true, 4.25)));
float i = vec3(bool(0.0), bool(1.0), f).y;
int j = (int(b) * int(1));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(4.5, 3.5, l, true) + k);
	if (true)
		if (int(j) + f >= int(float(d)))
			e = vec4(int(true) * int(1.0), (float(i)), h == ivec2(c, g), f * f);
		else 
			v_color = vec4(float(-4.0), true, float(-0.75), c) * vec4(int(d), c, int(b), a);
}
