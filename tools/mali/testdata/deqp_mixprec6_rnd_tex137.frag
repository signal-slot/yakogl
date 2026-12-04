precision mediump float;
varying mediump vec4 o;
const bool b = bool(1);
const bool c = (bvec3(1.0, 0.25, b).x);
uniform mediump int d;
varying mediump vec2 f;
varying mediump float g;
varying mediump float h;
varying mediump float i;
varying mediump float j;
const float k = (vec2(-0.25, -7.75)).g;
uniform mediump float l;
varying mediump float m;
uniform mediump vec4 n;

void main()
{
	gl_FragColor = o.sptq;
	gl_FragColor = (n * gl_FragColor);
	vec4 a = vec4(-5.75, m, int(i), j) + vec4(l, 6.25, k, d).stpq;
	vec2 e = vec3(j, i, true).spt.gr;
	e = (vec2(h, g) + f);
	gl_FragColor = (vec4(d, c, b, -0.0) * a);
}
