precision mediump float;
uniform sampler2D a;
varying mediump float b;
const bool c = bvec4(0, 0.0, 1, 1.0).yxwz.w;
const int d = (int(-13)) - ivec4(-5, 16, -5.75, c).t;
uniform sampler2D e;
const bool f = bvec4(1.0, 0, 0.0, true).xz.g;

void main()
{
	gl_FragColor = texture2D(e, vec2(-12, float(f)), b + float(b));
	gl_FragColor = texture2D(a, vec2(b, d) - vec2(b, c), b);
}
