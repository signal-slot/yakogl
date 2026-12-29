precision mediump float;
varying mediump vec2 l;
uniform sampler2D k;
int a = ivec4(-8.5, float(8.5), bool(1), float(-11)).w;
varying mediump float b;
varying mediump float d;
varying mediump vec3 g;
uniform mediump int h;
const ivec4 j = (ivec4(true, 4, -15, true)) * ivec4(5, -13, 1, true).sptq;

void main()
{
	gl_FragColor = texture2D(k, l);
	int i = j.t;
	float f = b;
	int e = (int(i)) + 0 * h;
	a = int(-26) - a + i;
	a = (-5 - h);
	float c = float(5.25 * 1.0);
	a = int(g.x);
	vec4(float(f), -10, e, float(d)).rbga + vec4(c, b, bool(1), int(a)).zywx;
}
