precision mediump float;
varying mediump float c;
const bool b = 0 > 2;
int a = ivec2(0, 13).x;

void main()
{
	gl_FragColor = vec4(1.0, c, b, a).qstp;
}
