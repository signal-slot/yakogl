attribute vec4 dEQP_Position;
float n = float(-0.625) * vec3(1, -2, 13).r;
const float m = float(-4.25 + float(5.0));
const int l = (ivec2(9, 2.0)).g;
attribute float k;
const bool j = 4 * 1 < 3;
const float a = vec3(j, true, -3.0).b * float(-1.5);
uniform mediump float b;
const float c = -6.5;
attribute vec4 d;
int e = 3;
const int f = int(float(-1) + float(2.0));
float g = float(vec2(4, a).s);
attribute float h;
const float i = (vec4(-0.25, f, 8.75, j).x);
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(0, n, b, m) * vec4(k, 1.25, l, k) * (vec4(k, j, 0, 1));
	float(4) * i <= h * float(-1.5) - float(int(g)) + 0.001;
	if (int(e) * f > int(e) * 1)
		v_color = d - vec4(c, b, 1.75, a);
}
