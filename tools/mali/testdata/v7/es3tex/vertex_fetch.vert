#version 300 es
// fetches, sizes and gradients in a vertex shader
precision highp float;
precision highp int;
uniform highp sampler2D u_s;
uniform highp sampler2DArray u_a;
uniform highp usampler2D u_i;
in vec4 a_pos;
in vec4 a_v;
uniform float u_l;
out vec4 v_v;
void main() {
    gl_Position = a_pos;
    vec4 c = texelFetch(u_s, ivec2(a_v.xy), 0);
    c += vec4(texelFetch(u_i, ivec2(a_v.zw), int(u_l)));
    c += vec4(textureSize(u_s, 0), textureSize(u_i, int(u_l)));
    c += textureGrad(u_a, a_v.xyz, a_v.zw, a_v.yx);
    v_v = c;
}
