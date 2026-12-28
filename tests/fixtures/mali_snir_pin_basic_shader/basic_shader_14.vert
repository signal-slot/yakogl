attribute vec4 dEQP_Position;
vec4 c = vec4(-6.25, 10.0, -3.5, -8.0) + vec4(true, -1, 0.0, false);
float d = (float(0.400001));
float e = float(8.2) + float(-3);
uniform mediump int f;
bvec3 g = (bvec3(0, 0, 1));

void main()
{
	gl_Position = dEQP_Position;
	g = (bvec3(0, d, d));
	c = vec4(f, true, e, d).bgra;
}
