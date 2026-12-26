precision mediump float;
const bool b = true;
const int c = (int(7) - 6);
const float d = (float(12.0) - 8.0);
const ivec4 e = (ivec4(1.0, 1, b, c) * ivec4(true, c, 1.0, 1));
varying mediump float f;
varying mediump float g;

void main()
{
	(ivec4(g, f, c, d) * e) * ivec4(true, 0 + 1, float(5.0) - d, c);
	int a = 0;
	gl_FragColor = vec4((float(0.5)), (b), a, true);
}
