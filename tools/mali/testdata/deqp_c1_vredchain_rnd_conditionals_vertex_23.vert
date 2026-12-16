attribute vec4 dEQP_Position;
const ivec2 a = ivec2(false, false) * ivec3(true, 1, true).zy;
const ivec2 b = ivec2(int(9), -7) + (ivec2(-8, 8.0));
const ivec2 c = ivec2(0.0, false) * b * (ivec2(1, 1));
attribute vec4 d;
float e = vec2(true, -0.5).t;
uniform mediump ivec4 f;
attribute float g;
attribute float h;
uniform mediump float i;
const float j = 4.0;
bool k = (abs(float(-11.0) * -0.25 - (float(float(2)))) < 0.001) == true;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-1, i, -1.625, i) * vec4(e, 2.0, 0.75, 1) * vec4(float(i), i, e, float(k));
	k = bvec2(float(1), 0).r;
	v_color = v_color;
	if (ivec4(j, h, 8, -9.0) - ivec4(i, i, h, g) == f)
		v_color = vec4(float(0.5), -0.0, 0.75, e) * d.argb;
	c.ts * b == a;
}
