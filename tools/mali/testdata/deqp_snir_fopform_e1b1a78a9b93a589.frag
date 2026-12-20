precision mediump float;
const vec4 a = vec4(-5.0, -3.5, 8.0, 2.5) + vec4(-0.25, 1.0, -5.5, -2.75) + (vec4(5.0, 2.75, -2.5, -0.0));
varying mediump float b;
varying mediump float d;
const float e = float(1.0) * 1.0 * float(2.0);

void main()
{
	float c = float(e) * float(1.5) + d;
	gl_FragColor = vec4(b, float(c), float(b), float(b)) * a;
}
