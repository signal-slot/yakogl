attribute vec4 dEQP_Position;
ivec4 c = ivec4(true, -12, -6, -14) + ivec4(true, 4.5, 8.75, 6.25);
const bool d = ivec2(1.0, false) == ivec2(true, 0);
float f = float(int(d));
int g = int(5.5) * int(1);
int h = ivec2(d, -7).y;

void main()
{
	gl_Position = dEQP_Position;
	int e = int(h) + g;
	c = ivec4(e, f, e, d).rbag;
}
