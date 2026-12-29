precision mediump float;
const bool a = bvec3(true, 1.0, false).g;
float b = float(0);
int c = int(8.0) + int(-8);

void main()
{
	gl_FragColor = vec4(c, float(b), a, bool(1.0));
}
