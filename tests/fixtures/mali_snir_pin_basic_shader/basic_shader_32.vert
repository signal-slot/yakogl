attribute vec4 dEQP_Position;
uniform mediump ivec2 g;
ivec2 h = ivec2(-3.0, 7.25) * ivec2(true, true);
ivec2 i = ivec2(4.0, -5) + ivec2(-3, 0.0);
const bool j = (bool(true));
const int k = (int(1));
varying mediump float b;

void main()
{
	gl_Position = dEQP_Position;
	b = (float(3.5));
	if (true)
		h = h + ivec2(k, j);
	else 
		i + h == g - g;
}
