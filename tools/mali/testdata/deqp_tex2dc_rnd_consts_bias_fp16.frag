precision mediump float;
uniform sampler2D a;
varying mediump float b;
const int c = (ivec2(-5, -1.0)).g;
const bool d = ((bool(false)));
varying mediump vec4 e;
int g = ivec2(-7.75, -10.0).g - int(float(3.0));
uniform mediump int h;
const vec4 i = vec4(4.5, 0, 2.25, 5.75) - vec4(float(6.5), c, 4, float(6));

void main()
{
	gl_FragColor = i;
	vec4 f = gl_FragColor;
	gl_FragColor = vec4(float(b), -5, int(h), float(g)).grab;
	gl_FragColor = gl_FragColor * f * (e);
	gl_FragColor = texture2D(a, vec3(d, c, c).tp, b + b);
}
