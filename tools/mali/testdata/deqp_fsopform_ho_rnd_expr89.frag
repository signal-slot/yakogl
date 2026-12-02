precision mediump float;
varying mediump float a;
varying mediump float b;
uniform mediump float c;
bvec4 d = ((bvec4(true, false, true, false)));

void main()
{
	d = d;
	gl_FragColor = vec4(float(c), (float(c)), float(float(b)), (float(a)));
}
