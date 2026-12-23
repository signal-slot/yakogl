precision mediump float;
uniform sampler2D b;
varying mediump float c;
const bool d = true;
uniform samplerCube e;
vec4 h = (vec4(false, -15, d, -3.5) - vec4(5, d, d, -12));
varying mediump vec4 i;
uniform mediump vec4 j;
varying mediump float k;
const float l = float(float(-14) + float(1));
const int m = int(int(3) * 1);

void main()
{
	gl_FragColor = texture2D(b, vec2(m, l) * vec2(m, m), float(5.75) * c);
	vec4 g = vec4(-15, 24.0, -11, 0).yxwz * (vec4(-0.5, 0.5, d, 0.25));
	int f = m - ivec2(m, 4).y;
	h = g.tpsq - vec4(l, k, -7.0, 4) * vec4(-0.25, c, 1.25, -1);
	g = j + i - h.xzwy;
	vec4 a = textureCube(e, vec4(f, -2.5, true, f).ywx);
	a = texture2D(b, (vec2(d, c)), c);
}
