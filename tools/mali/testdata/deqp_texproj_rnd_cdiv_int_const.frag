precision mediump float;
const bool c = bvec2(1.0, float(0)).s;
varying mediump float b;
uniform sampler2D a;

void main()
{
	gl_FragColor = texture2DProj(a, vec3(int(c), b, 0.75));
}
