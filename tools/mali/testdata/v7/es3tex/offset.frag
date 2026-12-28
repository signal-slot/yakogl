#version 300 es
// texel offsets
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp sampler3D u_t;
uniform highp sampler2DShadow u_d;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = textureOffset(u_s, v_v.xy, ivec2(1, -2));
    c += textureOffset(u_s, v_v.yx, ivec2(-8, 7), u_l);
    c += textureLodOffset(u_a, v_v.xyz, u_l, ivec2(3, 4));
    c += textureOffset(u_t, v_v.xyz, ivec3(1, 2, -3));
    c += vec4(textureOffset(u_d, v_v.xyz, ivec2(-1, 0)));
    c += textureProjOffset(u_s, v_v.xyw, ivec2(5, 6));
    c += textureProjLodOffset(u_s, v_v, u_l, ivec2(5, -6));
    o_color = c;
}
