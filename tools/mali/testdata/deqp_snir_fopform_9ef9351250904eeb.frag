precision mediump float;
const vec4 a = vec4(7.75, 6.0, -9.5, -10.5) - vec4(3.5, 6.5, -2.5, -4.5) - (vec4(2.5, 0.5, -6, -5));
const int b = -1;
const float c = (vec2(-0.25, b)).x;
varying mediump float d;
const int e = 1;
varying mediump vec4 f;
const vec4 g = (vec4(-1.875, -5.5, -1.0, 5) - vec4(-6.5, -4, 2.5, 4.5));
uniform mediump ivec4 i;
uniform mediump int j;
vec2 k = vec2(c, 11.6) + vec2(11, -4.5) + vec4(-6.5, b, -6, false).xz;
varying mediump float l;

void main()
{
	gl_FragColor = (vec4(0.625, 1.5, 0.5, -1)) * (vec4(d, -0.5, 1, b));
	gl_FragColor = vec4(l, int(-12.5), -13, int(-10.5)) + vec4(3, -15.625, j, l) * gl_FragColor;
	ivec4 h = i * i * ivec4(l, e, true, d).garb;
	k = k;
	h = (ivec4(e, e, j, -7.0)) + (i);
	gl_FragColor = g;
	gl_FragColor = f * vec4(e, d, c, b) + gl_FragColor * a;
}
