precision mediump float;
uniform mediump float h;
const float g = float(float(0.5)) * (float(1.0));
const float f = 4.75 - 4.0;
const float e = -8.5 - float(-7.5);
const vec4 d = vec4(-7.0, 6.25, -4.75, 8.0) + vec4(1.0, 0.0, 5.5, -4.5) + vec4(-0.5, 1.25, 1.25, -8.25) * vec4(1.0, -0.75, 1.25, 0.5);
float c = -1.0;
vec2 a = ((vec2(e, 9.75)));
float b = float(4.75) + (float(-3.5));

void main()
{
	gl_FragColor = vec4(h, -10.0, 2.5, g) * vec4(0.75, f, e, c) + d * vec4(c, 1.5, b, c);
	a = (vec2(float(b), b));
}
