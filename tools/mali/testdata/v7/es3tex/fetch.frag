#version 300 es
// texelFetch: the level as 8.8 fixed point
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp sampler3D u_t;
uniform highp isampler2D u_i;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = texelFetch(u_s, ivec2(v_v.xy), 0);
    c += texelFetch(u_a, ivec3(v_v.xyz), int(u_l));
    c += texelFetch(u_t, ivec3(v_v.yzw), 1);
    c += texelFetchOffset(u_s, ivec2(v_v.zw), 2, ivec2(1, -1));
    c += vec4(texelFetch(u_i, ivec2(v_v.xw), 0));
    o_color = c;
}
