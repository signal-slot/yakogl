attribute vec4 dEQP_Position;
const bool l = ivec3(2, -6.75, -3.25) * ivec3(1.0, true, 1.0) == (ivec3(7, -1, 1.75));
const vec4 k = vec4(int(-8.0) * 1, int(4.0) * int(1.0), -2.0 + -1.0, float(-3.25));
const int j = ivec2(-2, -9).r * int(1.0);
attribute vec4 i;
varying mediump float e;
varying mediump vec4 a;

void main()
{
	gl_Position = dEQP_Position;
	e = float(l) * -0.25;
	a = k - vec4(-8, 3.5, -7, j) + (i);
}
