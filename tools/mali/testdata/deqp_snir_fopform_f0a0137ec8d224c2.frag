precision mediump float;
varying mediump float a;
varying mediump float b;
uniform mediump int c;
varying mediump float d;
int f = int(bool(1.0)) * int(1);
const int g = (int(1));
uniform mediump float h;
const ivec4 i = (ivec4(-13.0, g, 2.5, -9.5) + ivec4(5, 2.5, g, g));
const ivec4 j = ivec4(g, -9.75, 10, -4.0).pqst + (ivec4(5.25, -5.5, g, 7.5));

void main()
{
	int e = j.s + i.x;
	gl_FragColor = vec4(int(h) * g, int(f) - int(e), (d), float(c) * b);
	gl_FragColor = sqrt(vec4(a, b, false, int(a)));
}
