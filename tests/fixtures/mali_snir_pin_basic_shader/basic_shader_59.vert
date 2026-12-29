attribute vec4 dEQP_Position;
attribute float c;
attribute float d;
const int e = int(int(-4.0));
ivec2 f = ivec2(true, e) * ivec2(true, e);
const bool g = 2.75 <= float(3) + 0.001;

void main()
{
	gl_Position = dEQP_Position;
	if (true)
		f = ivec2(c, g) - ivec2(e, d);
	float b = float(e) - d;
	if (bool(0.75))
		b = (c);
}
