precision mediump float;
varying mediump vec3 f;
const int e = int(-5.0) * int(-3.5) * ivec2(10, 14).g;
uniform sampler2D d;
vec2 a = vec2(e, e) * vec2(float(16), bool(false));
uniform mediump int b;
const bool c = false;

void main()
{
	gl_FragColor = texture2DProj(d, f, float(float(e)));
	a = (vec2(float(c), b));
}
