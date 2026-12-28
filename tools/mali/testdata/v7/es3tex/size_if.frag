#version 300 es
// a texture size in a condition (dEQP-GLES3 texture_functions.texturesize)
layout(location = 0) out mediump vec4 o_color;
uniform highp sampler2D u_sampler;
uniform highp ivec2 u_texSize;
uniform highp int u_lod;
void main()
{
    o_color = (textureSize(u_sampler, u_lod) == u_texSize ? vec4(1.0, 1.0, 1.0, 1.0) : vec4(0.0, 0.0, 0.0, 1.0));
}
