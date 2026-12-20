precision mediump float;
vec4 a = vec4(-3.625, -4.375, -4.0, -3) * vec4(1.75, -1.5, -1.0, 1) - vec4(3.25, 4.25, 3.0, 3.375) * vec4(-2.0, 1.5, 1.25, -1);

void main()
{
	gl_FragColor = tan(sin(a));
	gl_FragColor = tan(gl_FragColor.tsqp);
	gl_FragColor = gl_FragColor;
}
