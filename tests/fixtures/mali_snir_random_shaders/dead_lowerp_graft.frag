precision mediump float;
varying mediump float d;

void main()
{
	float af = d * 2.0;
	ivec3(af, 1, 1);
	gl_FragColor = vec4(d);
}
