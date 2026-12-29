precision mediump float;
vec4 b = vec4(int(8.0), 5, float(7.5), -2);
varying mediump vec4 a;

void main()
{
	gl_FragColor = b + a;
}
