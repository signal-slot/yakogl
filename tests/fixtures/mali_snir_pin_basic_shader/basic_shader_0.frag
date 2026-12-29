precision mediump float;
float d = float(float(true));
uniform mediump int c;
const bool b = -2 < int(0);
const bool a = float(0.0) != float(0.0);

void main()
{
	gl_FragColor = vec4(float(d), c, float(b), a);
}
