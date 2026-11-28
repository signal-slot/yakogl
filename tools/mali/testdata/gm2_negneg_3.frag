precision mediump float;
varying vec3 vertex_normal;
varying vec4 vertex_position;
void main()
{
	vec3 e = normalize(-vertex_position.xyz);
	vec3 n = normalize(vertex_normal);
	gl_FragColor = vec4(max(0.0, dot(n, e)));
}
