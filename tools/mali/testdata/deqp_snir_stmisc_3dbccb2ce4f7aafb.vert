attribute vec4 dEQP_Position;
const float h = vec4(-0.875, -5.25, false, false).stpq.s;
const float g = (-9.5 + 1.5);
const float f = float((float(0.25)));
const vec4 e = vec4(float(1.5), vec4(-0.25, g, 16, -7).x, -1.0 * float(-0.25), float(float(-2)));
uniform mediump vec4 b;
const int c = -2 * ivec3(true, f, 1.0).b;
const vec4 d = vec4(-7.0, 13.0, -12, -7.25) + vec4(6.5, -3.0, 4.5, 7) - vec4(-1.75, int(8.0), -8, int(c));
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(h, g, 14, f) * e;
	v_color = d * vec4(0.5, 1, c, -1.5) + v_color.qstp;
	vec4 a = acos(atan(b));
	a = atan(v_color).agbr;
}
