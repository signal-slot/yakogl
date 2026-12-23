attribute vec4 dEQP_Position;
const int a = ivec4(float(-5.25), float(false), float(-3.0), int(-16)).z;
attribute float b;
const float c = vec3(float(5.5), a, float(a)).s;
const int d = -6;
const float e = vec2(bool(true), float(2.5)).g;
const float f = (-5.75) * -1.0;
const int g = (-2);
const int h = int((int(-9.0)));
const bool i = bool(int(0) + 0);
attribute float j;
const bool k = bvec4(0, float(1.0), float(0.25), i).w;
float m = vec4(h, 3, a, h).pt.y;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	int l = (int(m) - int(3.0));
	v_color = vec4(true, int(l), k, j - float(-3.5));
	v_color = (vec4(-2, f, b, b)) * v_color;
	v_color = (vec4(i, h, 5, g)).bgra;
	v_color = v_color;
	v_color = vec4(int(h), g, f, 3.5).agrb;
	v_color = v_color + vec4(-4, e, -4.5, 8).rgab;
	v_color = (vec4(c, d, 1.0, 5)) * v_color;
	v_color = v_color - vec4(c, b, -3.5, a).qpts;
}
