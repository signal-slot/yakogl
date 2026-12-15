precision mediump float;
varying mediump vec4 b;
int c = int(float(4.5)) - ivec4(true, true, -11, true).x;
const bool d = (float(0) + 0.001 >= float(0.5));
const float e = ((float(2.25)));

void main()
{
	gl_FragColor = vec4(float(vec4(e, d, c, c).zxwy != b));
}
