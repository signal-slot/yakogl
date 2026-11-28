precision mediump float;
const bool a = (bool(float(0.75)));
const ivec4 c = (ivec4(float(-4.5), float(a), int(-2), 1));
varying mediump float d;
uniform mediump float e;
uniform mediump vec4 f;
int g = (int(-8.5) * 1);
uniform mediump int h;
float i = (vec4(a, -5.85, 9.75, 9)).y;
const bool j = (bvec3(1.0, 0, a)).x;
const bool k = bool(bool(j));
int l = 15 - int(7) * int(1);
vec4 m = (vec4(20.875, 2, -1.0, -6.125) * vec4(-0.75, 0.75, -3.0, true));

void main()
{
	gl_FragColor = m + vec4(l, k, 4.25, -1) - (vec4(g, a, j, i));
	gl_FragColor = (vec4(h, i, h, g)) * f;
	float b = atan(e * d);
	gl_FragColor = vec4(c.a, acos(b), atan(float(b)), (a));
	gl_FragColor = sin((gl_FragColor));
}
