#version 300 es
// a texture size in a condition (dEQP-GLES3 texture_functions.texturesize), vertex
in highp vec4 a_position;
out mediump vec4 v_color;
uniform highp sampler2DArray u_sampler;
uniform highp ivec3 u_texSize;
uniform highp int u_lod;
void main()
{
    v_color = (textureSize(u_sampler, u_lod) == u_texSize ? vec4(1.0, 1.0, 1.0, 1.0) : vec4(0.0, 0.0, 0.0, 1.0));
    gl_Position = a_position;
}
