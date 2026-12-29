precision mediump float;
const vec4 b = vec4(-3.5, 1.5, 8, 10.75) - vec4(-8.25, 2.5, 4.0, 5);
const vec4 a = vec4(-5.5, -4.0, 1, -4).yzwx;

void main()
{
	gl_FragColor = b + a;
}
