precision mediump float;
varying mediump float a;
const bool b = (bvec4(0.0, false, 0.5, 1)).z;
varying mediump float c;

void main()
{
	gl_FragColor = atan(vec4(c, b, false, a)).yxzw;
}
