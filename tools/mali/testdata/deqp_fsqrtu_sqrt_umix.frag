precision mediump float;
uniform mediump vec2 l;
varying mediump float d;

void main()
{
	gl_FragColor = sqrt(vec4(l.x, d, l.y, d));
}
