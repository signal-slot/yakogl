attribute vec4 dEQP_Position;
const int t = ivec2(float(true), bool(1)).x;
ivec2 u = (ivec2(-7, 9)).gr;
ivec2 v = ivec2(-7.75, -3.0) + ivec2(-5, -8.0) + (ivec2(2, 5.0));
const int w = (3) - 7 * int(1.0);
attribute vec3 x;
const int y = ivec2(true, -8).t - -7 * t;
const float z = float(int(-20.0)) * (0.25);
attribute float aa;
vec3 ab = (vec3(t, 10.75, -2.0) + vec3(4.75, 0.5, -3));
float ac = float(ivec3(true, y, 5.0).z);
attribute float ad;
uniform mediump float ae;
const bool af = true;
attribute vec3 ag;
int ah = ivec4(-8, af, true, z).s * ivec3(1, af, af).s;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	e = (vec2(-1.5, ad)).s;
	if (2 + 7 < -2 - ah)
		if (ag - vec3(0.0, af, ae) == vec3(2, ad, ac) + ab)
			v = ivec2(int(float(aa)), int(z) + y);
		else 
			e = x.t + float(w);
	v + (u * ivec2(t, true));
}
