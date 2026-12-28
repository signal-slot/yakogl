#version 300 es
// look-ups of mediump and lowp samplers: 16-bit results
precision highp float;
precision highp int;
uniform mediump sampler2DArray u_a;
uniform lowp sampler3D u_t;
uniform lowp sampler2DShadow u_d;
uniform mediump sampler2D u_s;
in vec4 v_v;
uniform float u_l;
layout(location = 0) out vec4 o_color;
void main() {
    vec4 c = texture(u_a, v_v.xyz);
    c += textureProj(u_t, v_v);
    c += vec4(texture(u_d, v_v.xyz));
    c += textureGrad(u_s, v_v.xy, v_v.zw, v_v.yx);
    c += texelFetch(u_s, ivec2(v_v.xy), 0);
    c += textureOffset(u_s, v_v.xy, ivec2(1, 1));
    o_color = c;
}
