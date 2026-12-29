attribute vec4 dEQP_Position;
const ivec2 i = ivec2(false, -5) + ivec2(1.0, 6.0);
int j = int(3.0) * int(1.0);
attribute float k;
uniform mediump float l;

void main()
{
	gl_Position = dEQP_Position;
	if (ivec2(l, k) != ivec2(j, 2.0))
		ivec2(float(k), j) * i;
}
