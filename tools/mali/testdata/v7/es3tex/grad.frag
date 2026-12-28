#version 300 es
// gradients: a GRDESC_DER look-up for the level
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp sampler3D u_t;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = textureGrad(u_s, v_v.xy, v_v.zw, v_v.yx);
    c += textureGrad(u_a, v_v.xyz, v_v.zw, v_v.yx);
    c += textureGrad(u_t, v_v.xyz, v_v.yzw, v_v.zyx);
    c += textureGradOffset(u_s, v_v.xy, v_v.zw, v_v.yx, ivec2(1, 2));
    o_color = c;
}
