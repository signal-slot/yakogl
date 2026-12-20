precision mediump float;
varying mediump float c;
float j = log2(6.125) + float(21.75);

void main()
{
	float g = log2(log(float(j)));
	gl_FragColor = vec4(g, c, 0.75, c);
}
