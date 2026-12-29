#version 300 es
// a texture size inside an argument that the body reads twice: made once
layout(location = 0) out highp vec4 o_color;
uniform highp sampler2D u_sampler;
uniform highp vec2 u_scale;
uniform highp int u_lod;
void main()
{
    o_color = vec4(length(vec2(textureSize(u_sampler, u_lod)) * u_scale));
}
