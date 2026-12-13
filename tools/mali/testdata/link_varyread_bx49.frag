precision mediump float;
const float j = 2.375;
const float i = (-1.25 + 1.0);
float h = float(0.75 * i);
varying mediump float g;
varying mediump vec4 b;
varying mediump vec4 c;
varying mediump float d;
varying mediump float e;
varying mediump float f;

void main()
{
	gl_FragColor = vec4(j, 4.0, -1.0, -1.5) * vec4(e, d, 1.0, i) * vec4(float(-0.0), float(f), h, float(g));
	vec4 a = vec4(e, f, e, f) - vec4(e, d, e, d) - c;
	a = b;
	a = b;
}
