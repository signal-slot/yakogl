precision mediump float;
varying mediump vec4 i;
int a = int(false) * int(1.0);
varying mediump float b;
uniform mediump float c;
varying mediump float d;
int e = int(5.0) - int(3);
const float f = 1.0 * 2.0;
int g = ivec2(2, 0.25).t;
const bool h = vec2(-1, -3.25) != vec2(f, 0);

void main()
{
	gl_FragColor = i;
	if (int(h) == e)
		a = g;
	else 
		a = int(f) - e;
	if (float(d) < float(c))
		-4;
	else 
		gl_FragColor = vec4(1, 1, int(b), a);
}
