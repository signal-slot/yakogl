precision highp float;
uniform float u_scale;
varying vec2 v_coord;

float square (float x)
{
	return x * x + u_scale;
}

float twice (float x)
{
	return square(x + 1.0);
}

float thrice (float x)
{
	float y = x * u_scale;
	return twice(y);
}

void main (void)
{
	float a = thrice(v_coord.x);
	gl_FragColor = vec4(a, square(v_coord.y), a * v_coord.y, 1.0);
}
