attribute vec4 dEQP_Position;
ivec4 t = ivec4(int(-3.5) >= -5, float(-17.0) + float(5), (bool(1)), float(-5.75) + float(5.5));
ivec4 u = ivec4(int(5), float(-10), int(-20.5), float(-5)).ywzx;
ivec4 v = ivec4((abs(float(-1) - (-1.0)) < 0.001) == true, (float(-1.0)), 0 + 6, float(int(2.75)));
int w = 6 + int(5) + int(-3.0) * 1;
float x = -22.25 * float(0.5) * float(int(1));
attribute float y;
attribute float z;
const float aa = float(float(2.0) * 0.5);
float ac = -43.75 * 0.5;
varying mediump float c;
varying mediump float n;
varying mediump float m;
varying mediump float f;
varying mediump float r;

void main()
{
	gl_Position = dEQP_Position;
	c = vec4(int(w), int(0), int(w), x).y;
	n = float(0.5) * aa * (float(1));
	m = vec4(x, w, ac, -3).q + vec4(false, w, w, w).s;
	f = (-6.5) * float(1);
	r = float(z) - -3.0 - c;
	float ab = float(vec2(16.5, x).s);
	if ((int(3.5)) <= 7 + -3)
		if (bvec4(true, true, false, 0).zyxw.x)
			f = vec3(true, 4.0, x).t * -1.5;
		else 
			u = ivec4(-14.0, 4.0, -20, ac).zxwy + ivec4(ab, w, float(true), aa);
	else 
		t = ivec4(z, y, x, w) - v - u;
	t = t;
}
