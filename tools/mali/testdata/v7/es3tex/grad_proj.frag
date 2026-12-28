#version 300 es
// projective gradients, and a shadow one
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler3D u_t;
uniform highp sampler2DShadow u_d;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = textureProjGrad(u_s, v_v.xyz, v_v.zw, v_v.yx);
    c += textureProjGrad(u_t, v_v, v_v.yzw, v_v.zyx);
    c += textureProjGradOffset(u_s, v_v, vec2(0.5, 0.25), v_v.yx, ivec2(1, 2));
    c += vec4(textureGrad(u_d, v_v.xyz, v_v.zw, v_v.yx));
    o_color = c;
}
