precision mediump float;
vec4 l = vec4(bool(0), bool(0), float(0), true);
vec4 a = vec4(-6, float(-0.5), int(-4.0), -2);
const bool c = (false);
const int d = (-2);
float e = (float(-1.5));
varying mediump float f;
float g = -12.5 + float(-0.8);
const float h = float(-8.25) + float(8);
const int i = int(8.75) + int(-8);
int j = int(10.25) + int(-7);
uniform mediump int k;

void main()
{
	gl_FragColor = l;
	if (int(k) < j)
		g = float(g);
	else 
		g = 8.3;
	if ((bool(i)))
		g = float(3) * float(h);
	vec4 b = a - vec4(f, e, -5, d);
	if (c)
		a = b.rgab;
}
