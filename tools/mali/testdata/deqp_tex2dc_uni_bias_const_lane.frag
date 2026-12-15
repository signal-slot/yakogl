precision mediump float;
uniform sampler2D a;
uniform mediump float u;
varying mediump vec2 c;
varying mediump float b;

void main()
{
	gl_FragColor = texture2D(a, vec2(b, 3.0), u);
}
