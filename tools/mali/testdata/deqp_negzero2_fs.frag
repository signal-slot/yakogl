precision mediump float;
varying mediump float g;
uniform mediump float o;

void main()
{
	gl_FragColor = vec4(g < float(false) * o ? 1.0 : 0.5, 0.0, 0.0, 1.0);
}
