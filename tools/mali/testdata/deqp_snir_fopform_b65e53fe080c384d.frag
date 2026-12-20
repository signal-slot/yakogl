precision mediump float;
varying mediump vec4 o;
uniform mediump vec4 n;
int m = 1;
varying mediump float c;
const float f = -5.0 - 3.5 - float(-1.0);
const bool g = bvec4(1.0, 1.0, 0.0, 1).gbra.p;
const bool h = (bvec3(1.0, g, 0.25)).x;
const bool i = bvec2(0, true).rg.y;
const float j = (float(-11.5)) - vec3(13, f, -2.5).b;
float k = vec3(f, 16.75, 12).y - log2(float(2.75));
varying mediump float l;

void main()
{
	gl_FragColor = o - n + exp2(vec4(m, m, 3, true));
	k = k;
	k = float(l * float(1.75));
	gl_FragColor = gl_FragColor;
	int d = int(j) + ivec4(true, -11, true, i).s;
	bool e = bool(ivec3(g, h, g).x);
	e = bool(f - -7.5);
	float b = sqrt(float(d) * float(-1));
	b = exp2(log2(float(c)));
	int a = 3;
	gl_FragColor = log2(sqrt(vec4(b, 3, a, 4)));
}
