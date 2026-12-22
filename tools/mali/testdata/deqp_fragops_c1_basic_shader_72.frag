precision mediump float;
const bool a = (true);
const int b = (int(true));
varying mediump float c;
vec2 d = vec2(-6.75, 8.25) + vec2(7.0, -6.0);
varying mediump vec4 e;
int f = int(7.25) * b;
const bool g = float(b) + 0.001 >= float(0);
const bool h = vec2(g, a) == vec2(true, b);
varying mediump vec2 k;
varying mediump vec4 j;
const vec4 i = vec4(-5.5, -3.5, 3.0, 1.5).grab;

void main()
{
	{
		f = int(b);
		d = k * d;
		gl_FragColor = j + i;
	}
	if (bvec4(h, c, g, f).z)
		d = e.gr;
	if (int(c) < int(b))
		gl_FragColor = vec4(float(1), int(b), 0, a);
}
