attribute vec4 dEQP_Position;
uniform samplerCube a;
attribute vec2 b;
uniform mediump float c;
attribute float d;
const int f = 17 + int(-3.0) - 4;
uniform sampler2D g;
attribute vec4 i;
const bool j = (bvec3(0.0, false, 0.25)).r;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = vec4(float(-8.25), float(-3.5), 0.25, int(3)) - (vec4(-2.5, -3, 1, 4));
	v_color = v_color.xzwy.stqp;
	v_color = (v_color - vec4(-4, 0, c, -2));
	v_color = v_color.qpts.yxwz;
	v_color = vec4(-5, -10.5, j, j).tpsq * (v_color);
	vec4 h = i;
	v_color = h.stqp;
	vec4 e = texture2D(g, (b));
	e = vec4(c, f, bool(1), false).qstp;
	v_color = textureCubeLod(a, vec3(c, d, float(c)), b.g);
}
