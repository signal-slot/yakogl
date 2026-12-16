precision highp float;
varying highp vec4 c;
varying highp float d;

void main()
{
	float z = d;
	gl_FragColor = c;
	if (d >= 1.25)
		gl_FragColor = vec4(c.x < -z, c.yzw);
	else
		z = 0.0;
}
