precision mediump float;
int i = ivec4(true, 5.25, true, 0).y - ivec4(7, -3.25, 7, 5.0).a;
varying mediump float h;
varying mediump float g;
uniform mediump float f;
uniform mediump int e;
varying mediump float d;
int c = (ivec4(5, -1.5, 7.5, -14)).x;
varying mediump float b;
varying mediump float a;

void main()
{
	gl_FragColor = vec4(vec4(i, i, h, g).g, f != float(b), vec2(c, e) != vec2(d, c), b < a);
}
