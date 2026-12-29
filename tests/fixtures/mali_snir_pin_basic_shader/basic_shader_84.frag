precision mediump float;
varying mediump vec4 i;
ivec2 a = (ivec2(true, 1));
int b = int(-11) * int(true);
float d = vec3(0, 1, -9.5).t;
float e = float(-6.0) - float(-2);
int f = (0);
const bool g = float(1.5) <= float(2.75) + 0.001;
const ivec2 h = ivec2(g, -2.0) + ivec2(false, 3);

void main()
{
	gl_FragColor = (i);
	if (bool(float(d)))
		a = h;
	else 
		gl_FragColor = vec4(int(g), false, float(0), f);
	float c = float(e) - float(d);
	a = ivec2(c, b) * a;
}
