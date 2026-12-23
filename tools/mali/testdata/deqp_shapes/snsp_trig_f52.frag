precision mediump float;
const bool a = true;
const bool b = (bool(int(1.0)));
float c = sin(tan(float(0)));
bvec4 d = bvec4(bool(float(1.0)), asin(float(0)), false, int(6.0) + -5);
const bool e = bvec3(int(0.75), float(0.25), float(0)).z;
const float f = float(-2.0) - float(-3);
const int g = int(8.0) * ivec2(-5, a).g;
const bool h = (bvec2(a, b)).g;
varying mediump float i;

void main()
{
	c = tan(atan(float(i)));
	d = bvec4(h, 9 - g, f, float(float(e)));
	gl_FragColor = atan(vec4(c, bool(c), b, a));
}
