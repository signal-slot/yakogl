attribute vec4 dEQP_Position;
uniform mediump int a;
const int b = int(0 * 1);
attribute float c;
uniform mediump int d;
attribute float e;
const int f = int(ivec2(-1.0, true).s);
const float g = float(bvec2(1, 1.0).r);
const float h = (-14.0 + 8.0);
const float j = (float(1.25));
const float k = (vec2(-1, 13)).s;
const float l = -6.5;
const vec4 m = vec4(1.5, vec4(l, 14.625, k, b).y, vec3(false, g, -5.5).b, float(-17.125) - float(-7.5));
uniform sampler2D n;
uniform sampler2D o;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(b, false, float(true), int(-9)) + vec4(b, a, l, -10) * vec4(b, false, j, e);
	v_color = texture2DProj(o, v_color.yxw);
	v_color = vec4(false, int(true), float(0), float(9)).gbar;
	v_color = v_color;
	vec4 i = texture2DLod(n, vec2(h, 3.25) * vec2(d, false), e - k);
	i = (m) + vec4(-6.5, l, 1, -5.5) * vec4(k, 1.0, j, -1.0);
	v_color = i.qpst + vec4(-4, 4.5, h, 4) * vec4(-1.0, 1.0, g, -2.0);
	v_color = v_color * vec4(1, f, -1.5, e) * (vec4(d, c, b, a));
}
