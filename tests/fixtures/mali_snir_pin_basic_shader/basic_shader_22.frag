precision mediump float;
vec4 d = vec4(11.5, 8.5, -1.5, -8.5) - vec4(6.5, 7, 1, -6);
const vec4 c = vec4(-4.0, -1, 3, 3.25);
int a = int(float(5.75));
float b = float(5.0) * 1.5;

void main()
{
	gl_FragColor = d + c;
	if (float(b) <= float(a) + 0.001)
		gl_FragColor = (gl_FragColor);
}
