precision mediump float;
const vec4 h = vec4(2, -3.0, 1.75, 3.75).grba;
const vec4 g = vec4(3.75, float(-2.0), float(-2.5), int(-5));
const float a = -1.0 * float(0.5);
vec3 b = vec3(true, 4, a) + vec3(a, true, true);
varying mediump vec3 c;
const bool d = float(4.5) + 0.001 >= float(6);
const bool e = bool(float(0.0));
int f = (int(0.75));

void main()
{
	gl_FragColor = h + g;
	if (float(f) <= 4.0 + 0.001)
		(float(e)) != float(-0.5) - float(d);
	else 
		b = c.pts;
	gl_FragColor = vec4(1, 2.0, a, -0.25) * gl_FragColor;
}
