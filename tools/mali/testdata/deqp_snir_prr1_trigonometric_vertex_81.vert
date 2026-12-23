attribute vec4 dEQP_Position;
int k = 1;
vec4 a = (tan(vec4(-1, 0.0, -0.5, 0)));
const float b = -1.25;
const float c = float(float(float(0.5)));
const int d = -2 * (int(true));
const float e = float(-0.25) + -4.0 - float(-5);
attribute vec4 f;
const int g = 7;
const int h = 5 - 3 - (int(4.0));
attribute vec4 j;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(0.0, 0, 1, b) * vec4(1.25, true, k, 0.25) * a.argb;
	float i = acos(j).r;
	a = vec4(i, h, -5.0, g).rgab + f * vec4(e, d, c, b);
	a = sin(sin(a));
	v_color = asin(atan(v_color));
}
