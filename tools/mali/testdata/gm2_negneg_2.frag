precision mediump float;
varying vec3 vertex_normal;
varying vec4 vertex_position;
void main()
{
	vec3 e = normalize(-vertex_position.xyz);
	gl_FragColor = vec4(e, 1.0);
}
