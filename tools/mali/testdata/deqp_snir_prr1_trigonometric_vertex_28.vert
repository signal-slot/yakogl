attribute vec4 dEQP_Position;
uniform mediump float a;
const int b = (ivec3(true, 0.0, true)).g;
attribute float c;
attribute float d;
uniform mediump vec4 e;
const bvec2 f = (bvec4(b, 0.25, 1.0, 1)).wz;
attribute float g;
int h = ivec3(true, int(-8), b).g;
attribute float i;
int j = int(-8 - int(-6));
attribute float k;
int l = 5 * int(1.0) * ivec2(1.0, true).s;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(-17.35, -4.0, 7.05, 5.25) + vec4(l, l, 4.75, 7.0) - vec4(int(-5.0), float(j), int(7), 1.5);
	vec4 m = vec4(int(float(-5)), j * 1, int(k) - l, j - int(h));
	v_color = v_color;
	v_color = v_color.barg + m;
	v_color = vec4(l, k, j, i).qpst.ptqs;
	v_color = vec4(int(h), -2, true, g) + (v_color);
	f;
	v_color = (e) * vec4(c, d, 0.5, float(c));
	v_color = asin(asin(vec4(0.25, 0, b, a)));
	v_color = sin((v_color));
}
