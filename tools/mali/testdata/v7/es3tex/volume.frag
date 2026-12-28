#version 300 es
// 3D look-ups: r in a staging word
precision highp float;
precision highp int;
uniform highp sampler3D u_t;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = texture(u_t, v_v.xyz);
    c += texture(u_t, v_v.yzx, u_l);
    c += textureLod(u_t, v_v.xyw, u_l);
    c += textureProj(u_t, v_v);
    c += textureProjLod(u_t, v_v, 2.0);
    o_color = c;
}
