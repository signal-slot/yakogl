precision mediump float;
int b = ivec4(-3.5, int(-3.5), float(false), float(-1)).w;
varying mediump float c;
const bool d = bool((int(1.0)));
const bool e = d;

void main()
{
	b = int(bvec3(e, c, d).r);
	b = 1;
	float a = atan(sin(float(c)));
	gl_FragColor = sin(sin(vec4(c, b, a, false)));
}
