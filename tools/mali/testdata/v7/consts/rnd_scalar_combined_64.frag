// dEQP-GLES2.functional.shaders.random.scalar_conversion.combined.64
precision mediump float;
const float n = -4.0 * float(2.0) - -7.0;
const bool a = (bool(int(true)));
uniform mediump ivec4 b;
varying mediump vec3 c;
const bool d = (a);
varying mediump float e;
uniform mediump float f;
int g = 12 - int(5.0) * 1;
float h = 3.75;
varying mediump vec4 i;
vec4 j = vec4(a, float(3.25) + 6.75, float(int(8)), float(-7.75) + 6.5);
varying mediump vec4 k;
const int l = int(-5 - -7);
const float m = (-15.0) - float(-0.5) * n;

void main()
{
	gl_FragColor = vec4(float(2.5), float(h), float(h), float(-4.25)) * vec4(-1.75, n, -2, float(-1.0));
	j = vec4(-4.0, 3.5, float(m), int(l)) + j * k;
	gl_FragColor = (i + gl_FragColor);
	vec3(int(h) - g, f + e, d) + c;
	(b) * (ivec4(1.0, float(1), int(a), int(a)));
}
