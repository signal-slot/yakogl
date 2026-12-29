precision mediump float;
float h = float(-0.875) * float(-1.75);
const float g = float(2.25) * 2.0;
const float f = float(-0.5) + -7.0;
float e = float(-4.5);
float d = float(3.5) + float(0.0);
bvec4 a = bvec4(true, false, 0.5, 1.0).abgr;
const int b = -6 - -7;
const int c = int(-8.0) + int(8.0);

void main()
{
	gl_FragColor = vec4(h, 8, g, -3.0) + vec4(-1.0, f, e, d);
	a = bvec4(c, 0, b, float(1.0));
}
