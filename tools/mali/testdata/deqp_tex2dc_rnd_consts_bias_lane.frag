precision mediump float;
uniform sampler2D a;
varying mediump float b;
const int c = (ivec2(-10.0, -1.5).r);
const bool d = (bool(bool(0)));
const bool e = (bool(int(0.0)));
const float f = float(float(-1.25) + float(-2));
varying mediump vec4 g;
const float h = 0.75;
const float i = (float(1.5) * float(-1));
vec4 j = vec4(0.125, 1.625, float(-1.125), float(-8)) - vec4(0.0, 1.875, -16, -5.5) * vec4(2, 2.0, 0.25, 1.0);
float k = h;

void main()
{
	k = float(float(c)) * float(float(d));
	gl_FragColor = j * vec4(-2, i, h, -1) * (g);
	gl_FragColor = (gl_FragColor) + (vec4(f, e, false, b));
	gl_FragColor = (texture2D(a, vec2(d, c), float(b)));
}
