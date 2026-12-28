precision mediump float;
const bool a = bool(exp2(0.0));
const bool b = (a);
const bool d = bool(bvec3(1.0, 0, 0).s);
uniform mediump ivec4 f;
const int h = -8 - int(-7) + int(float(2));
int i = 5 - int(-7.0) - ivec2(4, -8.0).s;
const int j = int(5) + int(0.0) - (int(4.0));

void main()
{
	float g = float(bool(b)) * (float(j));
	int e = (i * int(h));
	g = (exp2(float(g)));
	float c = (float(b));
	gl_FragColor = vec4((int(g)), f.w, e, b);
	c = sqrt(c);
	gl_FragColor = log(exp2(vec4(d, c, b, a)));
}
