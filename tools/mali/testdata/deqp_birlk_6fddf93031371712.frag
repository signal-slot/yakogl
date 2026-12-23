precision mediump float;
varying mediump float g;
const bool f = bool(true);
const int b = 1 * 1 * 1;
const int c = int(float(int(-8)));
const bool d = f;
const ivec3 e = ivec3(-2.75, true, f) * ivec3(-2.5, true, d) * (ivec3(-2.25, 0.75, f));

void main()
{
	gl_FragColor = atan(vec4(int(b), g, int(0), f));
	ivec3 a = e;
	a = ivec3(int(true), ivec2(d, d).r, c * b);
}
