precision mediump float;
varying mediump vec4 e;
varying mediump float d;
const float c = float(-4.0);
vec3 a = vec3(-2.75, 9, -9).zxy;
uniform mediump vec3 b;

void main()
{
	gl_FragColor = e + vec4(d, -1.5, 5, c);
	a = b.yzx;
	a = a;
}
