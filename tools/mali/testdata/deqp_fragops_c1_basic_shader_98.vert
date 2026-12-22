attribute vec4 dEQP_Position;
const vec4 ah = vec4(float(-1), 16.0, 8.0, 3);
const vec4 ag = vec4(-1, 4, 2.5, -2) - vec4(-2, -4, -1.5, 2.0);
const float af = (-7.5);
attribute float ae;
attribute float ad;
attribute float ac;
const float ab = 8.5 - float(2.5);
attribute float v;
const ivec3 w = ivec3(-2, 8.0, -4) + ivec3(3, -7, 5.0);
uniform mediump ivec3 x;
const int y = int(2) - 0;
const int z = ivec4(y, ab, 4.75, y).r;
uniform mediump int aa;
varying mediump vec4 b;
varying mediump vec4 a;
varying mediump float t;
varying mediump float s;
varying mediump float q;

void main()
{
	gl_Position = dEQP_Position;
	b = ah - ag;
	a = vec4(3.0, -12.5, -7.0, af) + vec4(v, 5, ae, ad);
	s = ac - ab;
	q = -2.0 + float(3);
	t = float(aa);
	if (ivec2(z, q) != ivec2(y, q))
		x * w;
	else 
		s = v;
}
