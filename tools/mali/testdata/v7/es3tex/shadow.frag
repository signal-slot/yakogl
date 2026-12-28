#version 300 es
// shadow look-ups of the three shadow samplers, the comparator a staging word
precision highp float;
precision highp int;
uniform highp sampler2DShadow u_s;
uniform highp sampler2DArrayShadow u_a;
uniform highp samplerCubeShadow u_c;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = vec4(texture(u_s, v_v.xyz));
    c += vec4(texture(u_a, v_v));
    c += vec4(texture(u_c, v_v));
    c += vec4(texture(u_s, v_v.yzw, u_l));
    c += vec4(textureLod(u_s, v_v.xyw, u_l));
    c += vec4(textureProj(u_s, v_v));
    c += vec4(textureProjLod(u_s, v_v.wzyx, 1.0));
    o_color = c;
}
