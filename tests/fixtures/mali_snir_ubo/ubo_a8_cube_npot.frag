varying mediump vec3 v_texCoord;
uniform mediump float u_bias;
uniform mediump float u_ref;
uniform mediump vec4 u_colorScale;
uniform mediump vec4 u_colorBias;
uniform mediump samplerCube u_sampler;

void main (void)
{
    gl_FragColor = textureCube(u_sampler, v_texCoord) * u_colorScale + u_colorBias;
}
