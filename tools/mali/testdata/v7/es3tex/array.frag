#version 300 es
// 2D array look-ups: the layer rounded in the shader (F32_TO_U32.rtne)
precision highp float;
precision highp int;
uniform highp sampler2DArray u_a;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = texture(u_a, v_v.xyz);
    c += texture(u_a, v_v.yzx, 1.5);
    c += textureLod(u_a, v_v.xyw, u_l);
    c += textureLod(u_a, v_v.wzy, 0.0);
    o_color = c;
}
