attribute vec4 dEQP_Position;
attribute float a;
const int b = (ivec3(5.75, false, -15).t);
float c = vec2(bool(true), int(6.0)).y;
uniform mediump int d;
attribute vec3 f;
attribute vec3 g;
attribute vec4 h;
int i = int(-8) * ivec2(6.75, true).t;
float j = (vec4(-3.0, b, -5, -4.75)).p;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = (vec4(j, i, j, i)) + h.tpsq;
	c = g.g - (c);
	float e = (f).z;
	v_color = (v_color.argb);
	v_color = (vec4(int(b), float(e), float(d), float(c)));
	v_color = sin(asin(vec4(b, a, 0, 0)));
}
