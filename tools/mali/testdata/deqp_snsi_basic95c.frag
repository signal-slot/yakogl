precision mediump float;
const float l = (3.0 - float(6.0));
const float k = float(-13.0) * -0.5;
varying mediump vec4 b;
varying mediump float c;
varying mediump float d;
varying mediump float e;
varying mediump float f;
varying mediump float g;
varying mediump vec4 h;

void main()
{
	gl_FragColor = vec4(float(float(l)), -8.0, float(g) * float(f), -13.25 + k);
	vec4 j = (vec4(-0.75, -13.0, 5.25, d)) - vec4(8.0, c, 4.25, 2.0) * vec4(0.25, 1.25, 1.75, e);
	vec4 i = (j - gl_FragColor);
	gl_FragColor = i * h;
	vec4 a = vec4(g, -0.5, f, e) * gl_FragColor * (vec4(-9.0, d, d, c));
	a = b;
}
