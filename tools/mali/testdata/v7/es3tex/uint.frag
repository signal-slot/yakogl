#version 300 es
// uint samplers of the four dimensions: TEXC of a 32-bit format, never TEXS
precision highp float;
precision highp int;
uniform highp usampler2D u_s;
uniform highp usampler2DArray u_a;
uniform highp usampler3D u_t;
uniform highp usamplerCube u_c;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = vec4(texture(u_s, v_v.xy));
    c += vec4(texture(u_a, v_v.xyz));
    c += vec4(texture(u_t, v_v.yzw));
    c += vec4(texture(u_c, v_v.xyz));
    c += vec4(textureLod(u_s, v_v.zw, u_l));
    o_color = c;
}
