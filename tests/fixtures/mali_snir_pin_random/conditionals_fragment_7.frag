precision mediump float;
float d = float(-3.5) + float(6.0) - vec4(-3.0, -5.5, 9.75, 10.0).x;
const float c = float(0.75) * 1.0;
const int b = 2;
const int a = -5 * ivec2(1.0, c).s;

void main()
{
	gl_FragColor = vec4(4.5, -1.25, d, -3) * vec4(c, 1.5, -0.5, -2) + vec4(int(-3), b, int(3), int(a));
}
