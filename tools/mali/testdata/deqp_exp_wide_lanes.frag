precision mediump float;
uniform mediump int k;
varying mediump float o;

void main()
{
	gl_FragColor = vec4(float(o) - -7.25, k, o, k);
	gl_FragColor = exp(gl_FragColor.tspq);
}
