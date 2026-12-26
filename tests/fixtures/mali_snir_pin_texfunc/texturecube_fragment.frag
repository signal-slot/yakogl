varying mediump vec3 v_texCoord;
uniform lowp samplerCube u_sampler;

void main()
{
	gl_FragColor = textureCube(u_sampler, v_texCoord);
}
