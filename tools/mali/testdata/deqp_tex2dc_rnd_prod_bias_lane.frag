precision mediump float;
varying mediump vec2 g;
varying mediump vec2 f;
const bool e = true;
varying mediump float d;
varying mediump float c;
const int b = (ivec2(2, true)).x;
uniform sampler2D a;

void main()
{
	gl_FragColor = texture2D(a, g * f, vec4(e, d, c, b).t);
}
