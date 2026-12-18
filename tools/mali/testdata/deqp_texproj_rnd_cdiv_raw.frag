precision mediump float;
varying mediump float c;
varying mediump float b;
uniform sampler2D a;

void main()
{
	gl_FragColor = texture2DProj(a, (vec3(c, b, -2.5)));
}
