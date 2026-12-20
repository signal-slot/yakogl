precision mediump float;
const int b = ivec2(int(7.25), 1).g;
float a = inversesqrt((float(2)));

void main()
{
	gl_FragColor = log(exp2(vec4(b, true, true, a)));
}
