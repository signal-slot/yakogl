precision mediump float;
vec4 d = vec4(-7.0, -3.75, -8, -3.25) * vec4(0.5, -1.75, -1.0, 2.0);
const float c = vec4(6.5, 13, -5, -10).r;
varying mediump float b;
const int a = -15 + 8;

void main()
{
	gl_FragColor = d - vec4(-3.5, c, b, a);
}
