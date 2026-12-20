precision mediump float;
varying mediump float a;
const float b = -3.5;
const bool c = (bvec3(0, 1, true).z);
vec4 d = (vec4(-0.5, -11.5, 6.0, 1)).qspt;
const float e = -0.5;
float f = float(log(float(18)));

void main()
{
	gl_FragColor = vec4(float(-3.5) + float(f), 2.0 * float(1.0), float(-0.75) + 1.5, e);
	gl_FragColor = d * gl_FragColor + vec4(true, c, b, a);
}
