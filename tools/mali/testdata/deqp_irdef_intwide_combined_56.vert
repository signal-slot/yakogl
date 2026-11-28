attribute vec4 dEQP_Position;
vec3 m = vec3(-68.0, 4, -10.625) * vec3(-0.25, 1, -1.5) - vec3(int(5), float(true), float(5.15));

void main()
{
	gl_Position = dEQP_Position;
	m = m;
}
