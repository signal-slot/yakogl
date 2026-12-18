precision mediump float;
uniform sampler2D a;
varying mediump vec3 b;
const bool c = (bvec3(0, true, false)).y;
varying mediump float d;
uniform sampler2D e;
const int f = int(-5 + 6);
uniform mediump float g;
varying mediump float h;
varying mediump vec4 i;
varying mediump vec4 j;
const bool k = ((bool(1.0)));
uniform sampler2D m;
varying mediump vec2 n;
const bool o = bvec3(int(false), float(k), c).z;
const int p = (f - int(true));

void main()
{
	gl_FragColor = vec4(-7.25 + float(-0.5), c, int(-14.5) - -6, true);
	gl_FragColor = gl_FragColor * vec4(-1.0, -1.25, int(f), float(d));
	vec4 l = vec4(o, (int(p)), int(h) + int(d), (o));
	l = texture2D(m, vec2(p, o) + n, 4.25 + d);
	gl_FragColor = (vec4(int(f), float(k), h, k));
	gl_FragColor = j - i + (gl_FragColor);
	gl_FragColor = texture2DProj(e, vec3(float(h), d, g), (float(f)));
	gl_FragColor = texture2DProj(a, vec3(d, c, true) - b);
}
