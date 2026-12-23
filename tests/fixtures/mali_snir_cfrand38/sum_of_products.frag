precision mediump float;
varying mediump vec4 a;
const vec4 r = vec4(1.5, -2.0, 0.75, 3.0);
const vec4 q = vec4(-0.5, 2.25, 4.0, -1.25);

void main()
{
	gl_FragColor = a.wzyx + vec4(2.5, -3.0, 1.25, 0.5) * r * q + vec4(-7.0, -3.5, -3.0, 5.25);
}
