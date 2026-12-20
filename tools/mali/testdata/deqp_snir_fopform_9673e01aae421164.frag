precision mediump float;
varying mediump float a;
varying mediump float b;
uniform mediump float c;
varying mediump vec4 d;

void main()
{
	gl_FragColor = d;
	gl_FragColor = vec4((c), c, b, float(a) - float(5.0));
}
