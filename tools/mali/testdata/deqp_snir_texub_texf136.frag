precision mediump float;
uniform sampler2D a;
const int b = (int(10)) - int(float(5));
const bool c = (bvec3(0.0, true, 1).g);
varying mediump float e;
const ivec3 g = ivec3(float(4), c, true).spt;
int h = (int(-11) * int(1.0));
int i = ivec3(b, -11.0, true).g * ivec2(1, b).s;
uniform mediump float j;

void main()
{
	gl_FragColor = vec4(false, e, -9.3, i) - vec4(5.5, j, e, j) - (vec4(i, h, 0.6, -6.5));
	float d = e * float(-2);
	int f = b - int(4.0) - g.x;
	d = float(float(float(f)));
	gl_FragColor = texture2DProj(a, vec3(b, e, d) * vec3(c, b, 0.5));
}
