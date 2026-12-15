precision mediump float;
uniform mediump int l;
varying mediump float j;
varying mediump vec4 i;

void main()
{
	gl_FragColor = i;
	if (float(l) <= j + 0.001)
		gl_FragColor = i.zywx;
}
