precision mediump float;
varying mediump vec4 a;
varying mediump float b;
uniform mediump vec4 d;
varying mediump vec4 e;
const bool f = bvec2(int(1), float(0)).r;
const bool g = (bvec4(f, 1.0, 1.0, 1)).b;
float h = float(true) * float(int(4.5));
varying mediump vec3 i;
vec4 j = (vec4(-9, 0.75, g, false)) * vec4(1.0, 5.75, 0, -6).wxyz;
int k = (ivec4(0.5, g, -6, -5.25)).z;
int l = int(-14) - int(-7) - int(10.0) * int(15);
const ivec2 m = ivec2(9, -6) * ivec2(10, 1.0) + (ivec2(g, -8));

void main()
{
	h = (j).g;
	h = float(22.0) * h * (float(0));
	h = ((h));
	l = (m.y);
	j = vec4(g, float(l) - float(k), float(false) - float(k), bool(0));
	gl_FragColor = j;
	h = (vec2(3.25, -11)).x;
	float c = i.r - vec4(h, f, g, f).x;
	gl_FragColor = e * d;
	gl_FragColor = vec4(c, b, float(-1), 8) - (a);
}
