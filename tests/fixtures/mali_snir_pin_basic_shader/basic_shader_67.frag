precision mediump float;
float c = vec2(false, -5.25).s;
float b = vec3(0, 8.25, -9).r;
int a = int(-6) + int(6);

void main()
{
	gl_FragColor = (vec4(c, c, b, a));
	gl_FragColor = gl_FragColor.zwyx;
}
