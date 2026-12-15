precision mediump float;
uniform sampler2D a;
const int b = 1;
varying mediump float c;
varying mediump vec3 d;
varying mediump vec4 e;
vec4 f = (vec4(-10, -3.0, -11.5, -3.25)) + vec4(4.5, 2.5, 8, float(8));
varying mediump vec4 g;
vec4 h = vec4(true, false, true, true).xzwy + vec4(b, false, b, -2.0).rbag;
varying mediump float i;
const int j = ivec3(-10.25, -8.0, 5.5).s * b;
const bool k = false;
varying mediump float l;

void main()
{
	h = vec4(l, (bool(k)), vec4(j, k, c, j).s, i * c);
	gl_FragColor = g + f + e.tpsq;
	gl_FragColor = texture2D(a, d.yz, c - float(b));
}
