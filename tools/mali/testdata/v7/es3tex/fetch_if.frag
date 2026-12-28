#version 300 es
// an integer look-up in a condition
layout(location = 0) out mediump vec4 o_color;
uniform highp isampler2D u_sampler;
uniform highp ivec4 u_want;
void main()
{
    o_color = vec4(0.0);
    if (texelFetch(u_sampler, ivec2(1, 2), 0) == u_want)
        o_color = vec4(1.0);
}
