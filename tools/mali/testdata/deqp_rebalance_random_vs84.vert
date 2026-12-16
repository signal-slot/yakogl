attribute vec4 dEQP_Position;
const vec4 f = vec4(6.0, 1.375, -9.5, -16.875) - vec4(0, -3.5, -6.0, -8) + vec4(5.5, 5, -4, -4.5).rbag - (vec4(2.5, -8.0, -6.0, -0.5)).agrb - (vec4(float(7.0), ivec2(7, -1.25).s, float(float(-5.5)), 6.5 + -3.5));
vec4 e = vec4(12.0, 1.5, -4.5, 5).tsqp.agbr.sqtp - vec4(-0.25, 3, 15.5, 31.5) * vec4(1.0, true, 0.25, -0.5) * (vec4(-1.0, -1, 1.0, 0.25)) * (vec4(true, 2.5, -1.75, -2.5) * vec4(0.75, -0.5, -1.0, 0.5));
const vec4 d = (vec4((int(-1.0)) - (-1), float(0.0) != float(bool(0.0)), asin(exp2(float(-1))), -0.875 + 3.5 - log(float(19.625))));
attribute vec4 a;
attribute vec4 b;
attribute vec4 c;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = tan(tan(f + e) * tan((d)));
	if (false)
		v_color = log(c.xzwy);
	else 
		v_color = b.ragb.sqtp.tpsq * a;
}
