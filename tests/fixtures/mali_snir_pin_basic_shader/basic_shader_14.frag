precision mediump float;
const bool b = int(3.25) < 3;

void main()
{
	float a = float(0.75);
	gl_FragColor = vec4(b, 1, a, 0).sptq;
}
