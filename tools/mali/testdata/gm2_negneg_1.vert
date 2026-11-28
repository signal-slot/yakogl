attribute highp vec4 a_pos;
attribute highp vec3 a_n;
varying vec3 vertex_normal;
varying vec4 vertex_position;
void main()
{
	gl_Position = a_pos;
	vertex_normal = a_n;
	vertex_position = a_pos * 0.5 + vec4(0.25);
}
