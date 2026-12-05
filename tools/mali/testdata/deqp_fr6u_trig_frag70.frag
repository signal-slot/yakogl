precision mediump float;
const bool b = bool((0));
uniform mediump float c;
const float d = 7.0;
int f = (ivec3(true, true, true)).g;
int g = (int(true) + int(d));
const int h = int(vec2(d, -1).t);
float i = 11.5 * float(-0.75) * float(1.25);
const bool j = true;
const bool k = (j);
uniform mediump int l;

void main()
{
	f = l;
	g = int(k);
	g = int(j);
	gl_FragColor = vec4(i * float(h), g, f * int(1), d);
	int e = int(float(b)) + (1);
	gl_FragColor = vec4(int(d) + f, float(-4.05), (c), f - e);
	float a = (float(7)) - d;
	gl_FragColor = vec4(bvec4(c, a, b, 1).t, bool(bool(b)), a + float(1.5), bool(false));
	gl_FragColor = sin((gl_FragColor));
}
