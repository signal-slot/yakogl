attribute highp vec4 a_position;
attribute mediump vec3 a_in0;
varying mediump vec4 v_color;
uniform lowp samplerCube u_sampler;

void main()
{
	gl_Position = a_position;
	v_color = textureCube(u_sampler, a_in0);
}
