precision mediump float;
const int d = int(float(9.25) - float(12));
varying mediump float c;
varying mediump vec3 b;
uniform sampler2D a;

void main()
{
	gl_FragColor = texture2DProj(a, vec3(d, c, 5) - b);
}
