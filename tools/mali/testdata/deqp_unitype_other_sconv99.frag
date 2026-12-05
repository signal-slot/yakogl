precision mediump float;
const bool a = (bool(bool(1)));
const float b = float(6.75 + -6.5);
const float c = float(float(-11.0) + float(4));
const int d = (-5) - (-3);
uniform mediump float e;
vec4 f = vec4(3.75, d, -5.5, float(7.0)) * vec4(float(-1.5), float(-0.25), -1.0, float(-0.75));
float g = float(-22.125) - -5.5 + float(0.875) * 2.0;
const float h = 3.0 * 1.0;
const int i = int(float(-13) + float(5.0));
float j = float(-38.75) + 4.0 - 4.0;

void main()
{
	gl_FragColor = (vec4(j, i, h, g) - f);
	gl_FragColor = vec4(-8, e, d, float(c)) - gl_FragColor * vec4(b, a, a, 0.75);
}
