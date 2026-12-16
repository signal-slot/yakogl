attribute vec4 dEQP_Position;
attribute float a;
uniform mediump float b;
float c = atan(float(int(-8.0) + 5) - -2.0 * cos(float(false)));
const float d = (vec3(7.25 - float(3), ivec2(-13, -5.25).r, int(-1.0) + int(-3.0)).r);
uniform mediump ivec3 e;
uniform mediump ivec3 f;
uniform mediump ivec3 g;
varying mediump vec4 v_color;

void main()
{
	gl_Position = dEQP_Position;
	v_color = exp2(vec4(tan(sin(c)), false, g * ivec3(1.0, 1.0, true) == f - e, float(d) - c + 0.001 >= b * a));
}
