attribute vec4 dEQP_Position;
int f = 1;
const float g = -7.0;
const float h = float(-1.25) - -8.0;
ivec2 i = ivec4(-12, -4, h, true).qt;
ivec2 j = ivec2(true, -3.75) * ivec2(1.0, 1);
const float k = 2.75 * float(1.0);
ivec2 l = ivec2(-4, -1) + ivec2(8, -1.0);
ivec2 m = ivec2(3.5, -5.5) * ivec2(true, 1);
const bool n = ivec2(5.25, true) == ivec2(5.25, -1.75);
varying mediump float a;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	a = -0.25;
	c = a;
	if ((n))
		l = m - l;
	else 
		c = k - 3.0;
	if (j != i)
		c = -0.25;
	else 
		c = h + g;
	if (bool(float(f)))
		c = vec3(c, c, true).t;
	else 
		c = float(-0.0);
}
