#version 300 es
// integer samplers of lower precision: 32 bits all the same
precision highp float;
precision highp int;
uniform mediump isampler2D u_s;
uniform lowp usampler3D u_t;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = vec4(texture(u_s, v_v.xy));
    c += vec4(texture(u_t, v_v.xyz) & uvec4(255));
    o_color = c;
}
