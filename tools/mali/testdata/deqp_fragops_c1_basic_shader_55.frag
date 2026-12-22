precision mediump float;
const int f = int(int(-8));
varying mediump vec4 e;
ivec2 a = ivec2(true, f) * ivec2(1.0, true);
ivec4 b = ivec4(-1.0, -2.0, 3, -1.5).tspq;
varying mediump float c;
int d = int(2) - int(5);

void main()
{
	gl_FragColor = vec4(4.25, 1, f, c) + e;
	if (ivec4(d, c, 3, c) == b)
		a = a;
	else 
		a;
}
